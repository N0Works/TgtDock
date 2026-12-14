//! Idle Btrfs maintenance. No image writes other than kernel-verified extent sharing.
use crate::{
    Disk, Store, engine, idle, images,
    incremental::{Cache, Index},
    storage,
};
use anyhow::{Context, Result, ensure};
use blake2::{Blake2b512, Digest};
use chrono::{DateTime, Utc};
use chrono_tz::Tz;
use rusqlite::Connection;
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    fs::File,
    os::unix::{
        fs::{FileExt, MetadataExt},
        io::AsRawFd,
    },
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
    },
    thread::{self, JoinHandle},
};

pub(crate) const BLOCK: u64 = 64 * 1024;
pub(crate) const MAX_KEYS: usize = 1 << 20;

// Linux uapi/linux/fs.h: ioctl size excludes the trailing flexible array.
#[repr(C)]
#[derive(Default)]
struct Header {
    offset: u64,
    length: u64,
    count: u16,
    reserved: u16,
    reserved2: u32,
}
#[repr(C)]
#[derive(Default)]
struct Range {
    header: Header,
    fd: i64,
    offset: u64,
    bytes: u64,
    status: i32,
    reserved: u32,
}

pub(crate) fn share(src: &File, from: u64, dst: &File, to: u64) -> Result<()> {
    let mut range = Range {
        header: Header {
            offset: from,
            length: BLOCK,
            count: 1,
            ..Default::default()
        },
        fd: dst.as_raw_fd().into(),
        offset: to,
        ..Default::default()
    };
    // Both descriptors and the full one-destination buffer live through the ioctl.
    let rc = unsafe { libc::ioctl(src.as_raw_fd(), libc::_IOWR::<Header>(0x94, 54), &mut range) };
    if rc < 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    ensure!(
        range.status == 0 && range.bytes == BLOCK,
        "Btrfs rejected range: {}",
        range.status
    );
    Ok(())
}

pub(crate) fn btrfs(file: &File) -> Result<bool> {
    let mut info = std::mem::MaybeUninit::<libc::statfs>::uninit();
    if unsafe { libc::fstatfs(file.as_raw_fd(), info.as_mut_ptr()) } != 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(unsafe { info.assume_init() }.f_type == libc::BTRFS_SUPER_MAGIC)
}

#[derive(Default)]
pub(crate) struct Progress {
    cancel: AtomicBool,
    gate: Option<File>,
    preempted: AtomicBool,
    scanned: AtomicU64,
    pub matched: AtomicU64,
    pub limited: AtomicBool,
    pub reused: Mutex<HashSet<i64>>,
    pub cache_failed: AtomicBool,
}

impl Progress {
    pub fn check(&self) -> Result<()> {
        if let Some(gate) = &self.gate
            && gate.metadata()?.len() == 0
        {
            self.preempted.store(true, Relaxed);
            anyhow::bail!("Client connected");
        }
        ensure!(!self.cancel.load(Relaxed), "Cancelled");
        Ok(())
    }
}

fn scan(files: &[File], apply: bool, progress: &Progress, cache: Option<&Cache>) -> Result<()> {
    progress.check()?;
    let mut index = Index::start(cache, files, progress)?;
    let mut data = vec![0; BLOCK as usize];
    let mut other = data.clone();
    for (slot, file) in files.iter().enumerate() {
        let size = file.metadata()?.len();
        let mut cursor = 0;
        while let Some((mut pos, end)) = index.next(slot, cursor, size, progress)? {
            cursor = end;
            while pos < end {
                progress.check()?;
                let start = images::data_offset(file, pos, size)?;
                if start >= end {
                    break;
                }
                let hole =
                    unsafe { libc::lseek(file.as_raw_fd(), start as libc::off_t, libc::SEEK_HOLE) };
                ensure!(
                    hole > start as i64 && hole <= size as i64,
                    "Invalid data extent"
                );
                pos = start.next_multiple_of(BLOCK);
                while pos + BLOCK <= end.min(hole as u64) {
                    progress.check()?;
                    file.read_exact_at(&mut data, pos)?;
                    progress.scanned.fetch_add(BLOCK, Relaxed);
                    if data.iter().any(|&v| v != 0) {
                        let hash = u64::from_ne_bytes(Blake2b512::digest(&data)[..8].try_into()?);
                        if let Some(&(i, from)) = index.seen.get(&hash) {
                            let source = &files[i];
                            source.read_exact_at(&mut other, from)?;
                            if data == other {
                                if apply {
                                    progress.check()?;
                                    share(source, from, file, pos)?;
                                }
                                progress.matched.fetch_add(BLOCK, Relaxed);
                            }
                        }
                        index.add(slot, pos, hash, progress);
                    }
                    pos += BLOCK;
                }
                pos = hole as u64;
            }
        }
        if apply {
            progress.check()?;
            file.sync_data()?;
        }
    }
    progress.check()?;
    index.finish(cache, files, progress);
    progress.check()
}

fn eligible(d: &Disk, live: &str) -> Result<bool> {
    Ok(match (d.phase.as_str(), engine::report(live, d)?) {
        ("offline", None) => true,
        ("published", Some(block)) => engine::idle(block).is_ok(),
        _ => false,
    })
}

#[derive(Default)]
pub struct Optimizer {
    job: Option<JoinHandle<Result<()>>>,
    progress: Arc<Progress>,
    ids: Vec<i64>,
    skipped: usize,
    state: &'static str,
    apply: bool,
}

impl Optimizer {
    pub fn running(&self) -> bool {
        self.job.is_some()
    }

    pub fn view(&self, db: &Connection) -> Result<Value> {
        let (daily, timezone, idle_minutes) = read_schedule(db)?;
        Ok(
            json!({"daily": daily, "timezone": timezone, "idle_minutes":idle_minutes, "state": self.state, "apply": self.apply,
            "ids": self.ids, "skipped": self.skipped, "scanned": self.progress.scanned.load(Relaxed),
            "matched": self.progress.matched.load(Relaxed), "limited": self.progress.limited.load(Relaxed),
            "reused": self.progress.reused.lock().unwrap().len(), "cache_failed": self.progress.cache_failed.load(Relaxed)}),
        )
    }

    pub fn start(
        &mut self,
        store: &Store,
        apply: bool,
        selection: Option<&idle::Selection>,
    ) -> Result<()> {
        ensure!(!self.running(), "Optimization in progress");
        *self = Self {
            apply,
            state: "running",
            ..Self::default()
        };
        if let Err(err) = self.prepare(store, selection) {
            if self.progress.preempted.load(Relaxed) {
                self.state = "preempted";
                return Ok(());
            }
            eprintln!("Optimization preparation failed: {err:#}");
            self.state = "failed";
            anyhow::bail!("Cannot prepare optimization. Check disk status.");
        }
        Ok(())
    }

    fn prepare(&mut self, store: &Store, selection: Option<&idle::Selection>) -> Result<()> {
        let disks = store.all()?;
        self.skipped = disks.len();
        let live = engine::verified_targets(&disks)?;
        let mut groups = HashMap::<_, Vec<_>>::new();
        let mut waiting = Vec::new();
        for d in disks {
            if let Some(selected) = selection {
                let Some(&revision) = selected.get(&d.id) else {
                    continue;
                };
                if idle::revision(&d, &live)? != Some(revision) {
                    self.progress.preempted.store(true, Relaxed);
                    anyhow::bail!("Session changed");
                }
            }
            if !eligible(&d, &live)? {
                continue;
            }
            let Ok(files) = store.pieces(&d) else {
                continue;
            };
            let mut included = false;
            for p in files {
                if !btrfs(&p.file)? {
                    continue;
                }
                ensure!(
                    p.file.metadata()?.uid() == unsafe { libc::geteuid() },
                    "Unexpected disk identity"
                );
                p.file.try_lock().context("Image busy")?;
                groups
                    .entry(p.location.to_owned())
                    .or_default()
                    .push(((d.id, p.key.to_owned()), p.file));
                included = true;
            }
            if !included {
                continue;
            }
            self.ids.push(d.id);
            self.skipped -= 1;
            if d.phase == "published" {
                waiting.push(d);
            }
        }
        if groups.is_empty() {
            self.state = "empty";
            return Ok(());
        }
        let guard = if waiting.is_empty() {
            None
        } else {
            let (guard, watcher) = engine::maintenance_gate(&waiting)?;
            Arc::get_mut(&mut self.progress)
                .context("Unexpected shared progress")?
                .gate = Some(watcher);
            self.progress.check()?;
            Some(guard)
        };
        let disks = store.all()?;
        let current = engine::verified_targets(&disks)?;
        for d in disks.iter().filter(|d| self.ids.contains(&d.id)) {
            self.progress.check()?;
            if let Some(selected) = selection
                && idle::revision(d, &current)? != selected.get(&d.id).copied()
            {
                self.progress.preempted.store(true, Relaxed);
                anyhow::bail!("Session changed");
            }
            let references = current
                .lines()
                .filter(|line| {
                    line.trim()
                        .strip_prefix("Backing store path: ")
                        .is_some_and(|path| Path::new(path) == d.path())
                })
                .count();
            ensure!(
                eligible(d, &current)? && references == usize::from(d.phase == "published"),
                "Target changed during maintenance preparation"
            );
            store.pieces(d)?;
        }
        let progress = self.progress.clone();
        let apply = self.apply;
        self.job = Some(thread::Builder::new().spawn(move || {
            // Dropping the last exclusive lock lets TGT workers resume, including on error.
            let _guard = guard;
            for (location, group) in groups {
                let (keys, files): (Vec<_>, Vec<_>) = group.into_iter().unzip();
                let cache = apply.then(|| Cache::new(Path::new(storage::CONFIG), &location, keys));
                scan(&files, apply, &progress, cache.as_ref())?;
            }
            Ok(())
        })?);
        Ok(())
    }

    pub fn cancel(&self) {
        self.progress.cancel.store(true, Relaxed);
    }

    pub fn finish(&mut self, shutdown: bool) {
        if shutdown {
            self.cancel();
        }
        if self
            .job
            .as_ref()
            .is_some_and(|j| shutdown || j.is_finished())
        {
            let result = self.job.take().unwrap().join();
            self.state = match result {
                Ok(Ok(())) => "done",
                Ok(Err(_)) if self.progress.preempted.load(Relaxed) => "preempted",
                Ok(Err(_)) if self.progress.cancel.load(Relaxed) => "cancelled",
                error => {
                    eprintln!("Optimization failed: {error:?}");
                    "failed"
                }
            };
        }
    }
}

pub fn init_schedule(db: &Connection) -> Result<()> {
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS optimization (
        id INTEGER PRIMARY KEY CHECK(id=1), daily TEXT NOT NULL, last_day TEXT, timezone TEXT
    ); INSERT OR IGNORE INTO optimization(id,daily) VALUES (1,'');",
    )?;
    for (name, definition) in [
        ("timezone", "timezone TEXT"),
        ("idle_minutes", "idle_minutes INTEGER NOT NULL DEFAULT 0"),
    ] {
        let exists: bool = db.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('optimization') WHERE name=?1)",
            [name],
            |r| r.get(0),
        )?;
        if !exists {
            db.execute(
                &format!("ALTER TABLE optimization ADD COLUMN {definition}"),
                [],
            )?;
        }
    }
    Ok(())
}

pub fn read_schedule(db: &Connection) -> Result<(String, Option<String>, u32)> {
    Ok(db.query_row(
        "SELECT daily, COALESCE(timezone, CASE WHEN daily != '' THEN 'UTC' END), idle_minutes
         FROM optimization WHERE id=1",
        [],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?)
}

pub fn schedule(
    db: &Connection,
    daily: &str,
    timezone: Option<&str>,
    idle_minutes: u32,
) -> Result<()> {
    ensure!(
        idle_minutes == 0 || daily.is_empty() && matches!(idle_minutes, 1 | 5 | 10 | 15 | 30 | 60),
        "Invalid idle interval"
    );
    let bytes = daily.as_bytes();
    ensure!(
        daily.is_empty()
            || (matches!(
                bytes,
                [b'0'..=b'2', b'0'..=b'9', b':', b'0'..=b'5', b'0'..=b'9']
            ) && daily < "24:00"),
        "Invalid start time"
    );
    if let Some(zone) = timezone {
        zone.parse::<Tz>().context("Invalid time zone")?;
    }
    db.execute(
        "UPDATE optimization SET daily=?1, timezone=?2, idle_minutes=?3,
         last_day=CASE WHEN COALESCE(timezone,'UTC')=COALESCE(?2,'UTC') THEN last_day END
         WHERE id=1",
        (daily, timezone, idle_minutes),
    )?;
    Ok(())
}

pub fn due(
    db: &Connection,
    (daily, timezone, _): (String, Option<String>, u32),
    now: DateTime<Utc>,
) -> Result<bool> {
    if daily.is_empty() {
        return Ok(false);
    }
    let zone = timezone
        .context("Missing time zone")?
        .parse::<Tz>()
        .context("Invalid time zone")?;
    let local = now.with_timezone(&zone);
    if daily != local.format("%H:%M").to_string() {
        return Ok(false);
    }
    // A skipped wall minute never matches; a repeated one claims the local date only once.
    Ok(db.execute(
        "UPDATE optimization SET last_day=?1 WHERE id=1 AND last_day IS NOT ?1",
        [local.date_naive().to_string()],
    )? == 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn due(db: &Connection, now: DateTime<Utc>) -> Result<bool> {
        super::due(db, read_schedule(db)?, now)
    }

    fn sample(file: File, repeated: bool) -> File {
        let block = vec![42; BLOCK as usize];
        file.write_all_at(&block, 0).unwrap();
        if repeated {
            file.write_all_at(&block, BLOCK * 2).unwrap();
        }
        file.write_all_at(&vec![0; BLOCK as usize], BLOCK * 4)
            .unwrap();
        file.sync_data().unwrap();
        file
    }

    #[test]
    fn analysis_counts_both_kinds_of_matches_without_holes_or_zeroes() {
        let files = [
            sample(tempfile::tempfile().unwrap(), true),
            sample(tempfile::tempfile().unwrap(), false),
        ];
        let progress = Progress::default();
        scan(&files, false, &progress, None).unwrap();
        assert_eq!(progress.matched.load(Relaxed), 2 * BLOCK);
        progress.cancel.store(true, Relaxed);
        assert!(scan(&files, true, &progress, None).is_err());
        assert_eq!(size_of::<Header>(), 24);
        assert_eq!(size_of::<Range>(), 56);
    }

    #[test]
    fn login_before_cache_commit_preserves_the_baseline() -> Result<()> {
        let root = tempfile::tempdir()?;
        let cache = Cache::new(root.path(), "default", vec![(1, "a".repeat(32))]);
        let files = [sample(tempfile::tempfile()?, false)];
        let gate = tempfile::tempfile()?;
        gate.set_len(2)?;
        let progress = Progress {
            gate: Some(gate.try_clone()?),
            ..Progress::default()
        };
        let pending = Index::start(Some(&cache), &files, &progress)?;
        gate.set_len(0)?;
        pending.finish(Some(&cache), &files, &progress);
        assert!(progress.preempted.load(Relaxed));
        assert!(!progress.cache_failed.load(Relaxed));
        assert_eq!(fs::read_dir(root.path())?.count(), 0);
        assert!(scan(&files, false, &progress, None).is_err());
        assert_eq!(progress.scanned.load(Relaxed), 0);
        Ok(())
    }

    #[test]
    fn cache_skips_clean_data_and_rebuilds_after_corruption() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let cache = Cache::new(dir.path(), "default", vec![(1, "a".repeat(32))]);
        let files = [sample(tempfile::tempfile()?, false)];
        let run = || -> Result<Progress> {
            let progress = Progress::default();
            scan(&files, true, &progress, Some(&cache))?;
            Ok(progress)
        };
        let first = run()?;
        assert!(first.scanned.load(Relaxed) >= BLOCK);
        let second = run()?;
        assert_eq!(second.reused.lock().unwrap().len(), 1);
        assert_eq!(second.scanned.load(Relaxed), 0);
        let path = dir.path().join(format!("blocks-v2-{}", "a".repeat(32)));
        let mut contents = fs::read(&path)?;
        contents[8] ^= 1;
        fs::write(&path, contents)?;
        let third = run()?;
        assert_eq!(third.reused.lock().unwrap().len(), 0);
        assert_eq!(third.scanned.load(Relaxed), first.scanned.load(Relaxed));
        Ok(())
    }

    #[test]
    #[ignore = "requires an explicitly selected disposable Btrfs directory"]
    fn btrfs_sharing_preserves_independent_writes() {
        let dir = std::env::var("TGTD_TEST_BTRFS").unwrap();
        let files = [
            sample(tempfile::tempfile_in(&dir).unwrap(), true),
            sample(tempfile::tempfile_in(&dir).unwrap(), false),
        ];
        assert!(btrfs(&files[0]).unwrap());
        let progress = Progress::default();
        scan(&files, true, &progress, None).unwrap();
        assert_eq!(progress.matched.load(Relaxed), 2 * BLOCK);
        files[0].write_all_at(&[1], 0).unwrap();
        let mut byte = [0];
        for (i, offset) in [(0, BLOCK * 2), (1, 0)] {
            files[i].read_exact_at(&mut byte, offset).unwrap();
            assert_eq!(byte, [42]);
        }
        assert!(share(&files[0], 0, &files[1], 0).is_err());
    }

    #[test]
    fn only_offline_or_verified_idle_targets() {
        let mut disk: Disk = serde_json::from_value(json!({"id":1,"name":"a","location":"default","key":"0123456789abcdef0123456789abcdef","inode":4,"gib":1,"client":"pc","ip":"127.0.0.1","phase":"offline"})).unwrap();
        let idle = format!(
            "Target 1: {}\n    I_T nexus information:\n    LUN information:\n",
            disk.iqn()
        );
        assert!(eligible(&disk, "").unwrap());
        assert!(!eligible(&disk, &idle).unwrap());
        disk.phase = "published".into();
        assert!(eligible(&disk, &idle).unwrap());
        assert!(!eligible(&disk, "").unwrap());
        assert!(
            !eligible(
                &disk,
                &idle.replace("    LUN", "        I_T nexus: 1\n    LUN")
            )
            .unwrap()
        );
        assert!(!eligible(&disk, &idle.replace("LUN", "unknown")).unwrap());
    }

    #[test]
    fn migrate_utc_without_replaying_and_run_on_seoul_date() -> Result<()> {
        let db = Connection::open_in_memory()?;
        db.execute_batch(
            "CREATE TABLE optimization(id INTEGER PRIMARY KEY,daily,last_day);
            INSERT INTO optimization VALUES(1,'19:00','2026-01-01')",
        )?;
        init_schedule(&db)?;
        init_schedule(&db)?;
        assert_eq!(read_schedule(&db)?, ("19:00".into(), Some("UTC".into()), 0));
        assert!(!due(&db, "2026-01-01T19:00:30Z".parse()?)?);
        assert!(due(&db, "2026-01-02T19:00:00Z".parse()?)?);
        schedule(&db, "04:00", Some("Asia/Seoul"), 0)?;
        assert!(!due(&db, "2026-01-03T04:00:00Z".parse()?)?);
        assert!(due(&db, "2026-01-03T19:00:00Z".parse()?)?);
        assert!(!due(&db, "2026-01-03T19:00:59Z".parse()?)?);
        let day: String = db.query_row("SELECT last_day FROM optimization", [], |r| r.get(0))?;
        assert_eq!(day, "2026-01-04");
        Ok(())
    }

    #[test]
    fn schedule_validates_input_and_observes_dst() -> Result<()> {
        let db = Connection::open_in_memory()?;
        init_schedule(&db)?;
        assert_eq!(read_schedule(&db)?, (String::new(), None, 0));
        assert!(schedule(&db, "01:00", None, 10).is_err());
        assert!(schedule(&db, "", None, 2).is_err());
        schedule(&db, "", None, 10)?;
        assert_eq!(read_schedule(&db)?.2, 10);
        assert!(!due(&db, "2026-01-02T00:00:00Z".parse()?)?);
        for bad in ["24:00", "4:00", "00:60", "00:00Z", "ab:cd"] {
            assert!(schedule(&db, bad, None, 0).is_err());
        }
        assert!(schedule(&db, "04:00", Some("Invalid/City"), 0).is_err());
        let zone = Some("America/New_York");
        schedule(&db, "02:30", zone, 0)?;
        assert!(due(&db, "2026-03-07T07:30:00Z".parse()?)?);
        assert!(!due(&db, "2026-03-08T07:30:00Z".parse()?)?);
        assert!(due(&db, "2026-03-09T06:30:00Z".parse()?)?);
        schedule(&db, "01:30", zone, 0)?;
        assert!(due(&db, "2026-11-01T05:30:00Z".parse()?)?);
        assert!(!due(&db, "2026-11-01T06:30:00Z".parse()?)?);
        schedule(&db, "", zone, 0)?;
        assert!(!due(&db, "2026-11-02T06:30:00Z".parse()?)?);
        Ok(())
    }
}
