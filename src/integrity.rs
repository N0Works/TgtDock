//! Offline logical checksums. Absence of a record means a full zero block, not a skipped check.
use crate::{
    Disk, Store, engine, health,
    images::{self, Stamp, stamp},
    storage, token,
};
use anyhow::{Context, Result, ensure};
use aws_lc_rs::digest::{self, SHA256};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    fs::{self, File, OpenOptions},
    io::{BufReader, BufWriter, Read, Write},
    os::unix::{
        fs::{FileExt, MetadataExt, OpenOptionsExt},
        io::AsRawFd,
    },
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread::{self, JoinHandle},
};

const BLOCK: u64 = 1 << 20;
const HEADER: u64 = 36;
const RECORD: u64 = 40;
const INVALID: &str = "Invalid integrity baseline";

#[derive(Serialize, Deserialize, Clone)]
struct Anchor {
    generation: String,
    hash: [u8; 32],
    stamp: Stamp,
}

#[derive(Default, Serialize, Deserialize)]
struct Entry {
    anchor: Option<Anchor>,
    stale: Option<String>,
    state: String,
    at: String,
    checked: u64,
    differences: u64,
    offsets: Vec<u64>,
}

impl Entry {
    fn get(db: &Connection, disk: &Disk) -> Result<Self> {
        let data: Option<String> = db
            .query_row(
                "SELECT data FROM integrity WHERE disk=?",
                [&disk.key],
                |r| r.get(0),
            )
            .optional()?;
        match data {
            Some(s) => Ok(serde_json::from_str(&s).context(INVALID)?),
            None => Ok(Self::default()),
        }
    }
    fn save(&mut self, db: &Connection, disk: &Disk, state: &str, checked: u64) -> Result<()> {
        self.state = state.to_owned();
        self.at = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now())
            .to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        self.checked = checked;
        db.execute(
            "INSERT OR REPLACE INTO integrity VALUES (?,?)",
            params![disk.key, serde_json::to_string(self)?],
        )?;
        Ok(())
    }
}

pub fn view(db: &Connection, disk: &Disk) -> Result<Value> {
    let mut e = Entry::get(db, disk)?;
    if let Some(anchor) = &e.anchor
        && matches!(e.state.as_str(), "matched" | "recorded")
        && anchor.open(disk).and_then(|f| private(&f)).ok() != Some(anchor.stamp)
    {
        e.state = "unverified".into();
    }
    if e.state.is_empty() {
        return Ok(Value::Null);
    }
    Ok(
        json!({"state":e.state,"at":e.at,"checked":e.checked,"stale":e.stale,
        "baseline":e.anchor.is_some(),"differences":e.differences,"offsets":e.offsets}),
    )
}

pub fn invalidate(db: &Connection, disk: &Disk, reason: &str) -> Result<()> {
    let mut entry = Entry::get(db, disk)?;
    if entry.anchor.is_some() && entry.stale.is_none() {
        entry.stale = Some(reason.to_owned());
        entry.save(db, disk, "stale", 0)?;
    }
    Ok(())
}

pub fn forget(db: &Connection, disk: &Disk) -> Result<()> {
    let entry = Entry::get(db, disk)?;
    db.execute("DELETE FROM integrity WHERE disk=?", [&disk.key])?;
    if let Some(a) = entry.anchor {
        a.remove(disk);
    }
    Ok(())
}

fn path(disk: &Disk, generation: &str) -> Result<PathBuf> {
    ensure!(
        generation.len() == 32 && generation.bytes().all(|c| c.is_ascii_hexdigit()),
        INVALID
    );
    Ok(PathBuf::from(storage::CONFIG).join(format!("checks-{}-{generation}", disk.key)))
}

fn private(file: &File) -> Result<Stamp> {
    let m = file.metadata()?;
    ensure!(
        m.is_file()
            && m.nlink() == 1
            && m.uid() == unsafe { libc::geteuid() }
            && m.mode() & 0o077 == 0,
        INVALID
    );
    Ok(stamp(&m))
}

impl Anchor {
    fn open(&self, disk: &Disk) -> Result<File> {
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(path(disk, &self.generation)?)?;
        let s = private(&file)?;
        ensure!((s.0, s.1) == (self.stamp.0, self.stamp.1), INVALID);
        Ok(file)
    }
    fn remove(&self, disk: &Disk) {
        if self.open(disk).is_ok()
            && let Ok(p) = path(disk, &self.generation)
        {
            let _ = fs::remove_file(p);
        }
    }
}

pub(crate) struct Offline {
    pub disk: Disk,
    pub files: Vec<File>,
    stamps: Vec<Stamp>,
    pid: u32,
}

impl Offline {
    pub fn lock(store: &Store, id: i64) -> Result<Self> {
        let pid = engine::CHILD_PID.load(Ordering::Acquire);
        let disks = store.all()?;
        let live = engine::verified_targets(&disks)?;
        let disk = disks
            .into_iter()
            .find(|d| d.id == id)
            .context("Unknown disk")?;
        ensure!(
            disk.phase == "offline" && engine::report(&live, &disk)?.is_none(),
            "Unpublish this disk first"
        );
        let mut files = Vec::new();
        let mut stamps = Vec::new();
        for piece in store.pieces(&disk)? {
            let f = File::open(format!("/proc/self/fd/{}", piece.file.as_raw_fd()))?;
            f.try_lock().context("Image in use. Scan again.")?;
            stamps.push(stamp(&f.metadata()?));
            files.push(f);
        }
        let locked = Self {
            disk,
            files,
            stamps,
            pid,
        };
        locked.check(store)?;
        Ok(locked)
    }
    pub fn check(&self, store: &Store) -> Result<()> {
        let disks = store.all()?;
        let live = engine::verified_targets(&disks)?;
        let disk = disks
            .iter()
            .find(|d| d.id == self.disk.id)
            .context("Unknown disk")?;
        ensure!(
            health::healthy()
                && engine::CHILD_PID.load(Ordering::Acquire) == self.pid
                && !store.stopping.load(Ordering::Acquire)
                && engine::report(&live, disk)?.is_none()
                && serde_json::to_vec(disk)? == serde_json::to_vec(&self.disk)?,
            "Offline disk changed"
        );
        let parts = store.pieces(disk)?;
        ensure!(parts.len() == self.files.len(), "Offline disk changed");
        for (i, p) in parts.iter().enumerate() {
            ensure!(
                stamp(&p.file.metadata()?) == self.stamps[i]
                    && stamp(&self.files[i].metadata()?) == self.stamps[i],
                "Offline disk changed"
            );
        }
        Ok(())
    }
    fn header(&self, generation: &str) -> Result<Vec<u8>> {
        let ids: Vec<_> = self.stamps.iter().map(|s| (s.0, s.1, s.2)).collect();
        let identity = serde_json::to_vec(&(
            &self.disk.key,
            generation,
            &self.disk.location,
            &self.disk.split,
            ids,
            self.disk.gib * storage::GIB / BLOCK,
        ))?;
        let mut header = b"TDI1".to_vec();
        header.extend_from_slice(digest::digest(&SHA256, &identity).as_ref());
        Ok(header)
    }
}

#[derive(Default)]
pub(crate) struct Progress {
    pub cancel: AtomicBool,
    pub checked: AtomicU64,
}
impl Progress {
    fn advance(&self, offset: u64) -> Result<()> {
        ensure!(!self.cancel.load(Ordering::Acquire), "Cancelled");
        self.checked.store(offset, Ordering::Relaxed);
        Ok(())
    }
}

// The same stream drives creation and verification. A gap before the next record
// also has to match, including when an allocated block was punched out entirely.
pub(crate) fn fingerprint(file: &File, progress: &Progress) -> Result<[u8; 32]> {
    let mut hash = digest::Context::new(&SHA256);
    hash.update(b"TDSNAP1");
    hash.update(&file.metadata()?.len().to_le_bytes());
    blocks(std::slice::from_ref(file), progress, |offset, block| {
        hash.update(&offset.to_le_bytes());
        hash.update(block);
        Ok(())
    })?;
    Ok(hash.finish().as_ref().try_into()?)
}

fn blocks(
    files: &[File],
    progress: &Progress,
    mut emit: impl FnMut(u64, &[u8]) -> Result<()>,
) -> Result<()> {
    let mut buf = vec![0; BLOCK as usize];
    let mut base = 0;
    for f in files {
        let len = f.metadata()?.len();
        ensure!(len.is_multiple_of(BLOCK), "Invalid disk size");
        let mut pos = 0;
        while pos < len {
            progress.advance(base + pos)?;
            let next = images::data_offset(f, pos, len)?;
            ensure!((pos..=len).contains(&next), "Invalid data extent");
            if next == len {
                break;
            }
            pos = next / BLOCK * BLOCK;
            f.read_exact_at(&mut buf, pos)?;
            if buf.iter().any(|&x| x != 0) {
                emit(base + pos, digest::digest(&SHA256, &buf).as_ref())?;
            }
            pos += BLOCK;
        }
        base += len;
        progress.advance(base)?;
    }
    Ok(())
}

#[derive(Default)]
struct Differences {
    count: u64,
    offsets: Vec<u64>,
}
impl Differences {
    fn add(&mut self, pos: u64) {
        self.count += 1;
        if self.offsets.len() < 16 {
            self.offsets.push(pos);
        }
    }
}

struct Scan {
    anchor: Anchor,
    file: File,
    original: Stamp,
    create: bool,
}
impl Scan {
    fn start(locked: &Offline, old: Option<&Anchor>) -> Result<Self> {
        let (anchor, file) = if let Some(a) = old {
            (a.clone(), a.open(&locked.disk)?)
        } else {
            let generation = token();
            let file = OpenOptions::new()
                .create_new(true)
                .write(true)
                .mode(0o600)
                .open(path(&locked.disk, &generation)?)?;
            let s = private(&file)?;
            (
                Anchor {
                    generation,
                    hash: [0; 32],
                    stamp: s,
                },
                file,
            )
        };
        file.try_lock().context(INVALID)?;
        let original = private(&file)?;
        Ok(Self {
            anchor,
            file,
            original,
            create: old.is_none(),
        })
    }
    fn run(&mut self, locked: &Offline, progress: &Progress) -> Result<Differences> {
        let header = locked.header(&self.anchor.generation)?;
        let mut hash = digest::Context::new(&SHA256);
        hash.update(&header);
        let mut diff = Differences::default();
        if self.create {
            ensure!(
                storage::space(&self.file)?.0 > 8 * BLOCK,
                "Not enough configuration space"
            );
            let mut out = BufWriter::new(&self.file);
            out.write_all(&header)?;
            let mut n = 0u64;
            blocks(&locked.files, progress, |pos, data| {
                if n != 0 && n.is_multiple_of(1024) {
                    ensure!(
                        storage::space(&self.file)?.0 > 8 * BLOCK,
                        "Not enough configuration space"
                    );
                }
                n += 1;
                for bytes in [&pos.to_le_bytes()[..], data] {
                    hash.update(bytes);
                    out.write_all(bytes)?;
                }
                Ok(())
            })?;
            out.flush()?;
            self.file.sync_all()?;
            storage::sync_dir(std::path::Path::new(storage::CONFIG))?;
            self.original = private(&self.file)?;
            ensure!(self.original.2 == HEADER + n * RECORD, INVALID);
            self.anchor.hash.copy_from_slice(hash.finish().as_ref());
        } else {
            let size = locked.disk.gib * storage::GIB;
            let bytes = self.original.2.checked_sub(HEADER).context(INVALID)?;
            ensure!(
                bytes.is_multiple_of(RECORD) && bytes / RECORD <= size / BLOCK,
                INVALID
            );
            let mut input = BufReader::new(&self.file);
            let mut got = [0; HEADER as usize];
            input.read_exact(&mut got)?;
            ensure!(header == got, INVALID);
            let mut left = bytes / RECORD;
            let mut start = 0;
            let mut read = || -> Result<Option<(u64, [u8; 32])>> {
                if left == 0 {
                    return Ok(None);
                }
                ensure!(!progress.cancel.load(Ordering::Acquire), "Cancelled");
                let mut raw = [0; RECORD as usize];
                input.read_exact(&mut raw)?;
                hash.update(&raw);
                let pos = u64::from_le_bytes(raw[..8].try_into()?);
                ensure!(
                    pos >= start && pos < size && pos.is_multiple_of(BLOCK),
                    INVALID
                );
                start = pos + BLOCK;
                left -= 1;
                Ok(Some((pos, raw[8..].try_into()?)))
            };
            let mut expected = read()?;
            blocks(&locked.files, progress, |pos, data| {
                while let Some((offset, _)) = expected
                    && offset < pos
                {
                    diff.add(offset);
                    expected = read()?;
                }
                if let Some((offset, prior)) = expected
                    && offset == pos
                {
                    if data != prior {
                        diff.add(pos);
                    }
                    expected = read()?;
                } else {
                    diff.add(pos);
                }
                Ok(())
            })?;
            while let Some((pos, _)) = expected {
                diff.add(pos);
                expected = read()?;
            }
            ensure!(
                input.read(&mut [0])? == 0 && self.anchor.hash == hash.finish().as_ref(),
                INVALID
            );
        }
        Ok(diff)
    }
}

pub struct Job {
    locked: Arc<Offline>,
    progress: Arc<Progress>,
    task: JoinHandle<(Scan, Result<Differences>)>,
}
impl Job {
    pub fn start(store: &Store, id: i64, confirm: Option<&str>) -> Result<Self> {
        let disk = store
            .all()?
            .into_iter()
            .find(|d| d.id == id)
            .context("Unknown disk")?;
        ensure!(disk.phase == "offline", "Unpublish this disk first");
        let mut entry = Entry::get(&store.db, &disk)?;
        if let Some(name) = confirm {
            ensure!(name == disk.name, "Confirmation must match the disk name");
        } else {
            ensure!(
                entry.anchor.is_some() && entry.stale.is_none(),
                "No current integrity baseline"
            );
        }
        // This durable state is also the result after a crash, before any scan can finish.
        entry.save(&store.db, &disk, "unverified", 0)?;
        let locked = Arc::new(Offline::lock(store, id)?);
        let mut scan = Scan::start(
            &locked,
            if confirm.is_some() {
                None
            } else {
                entry.anchor.as_ref()
            },
        )
        .context(INVALID)?;
        let progress = Arc::new(Progress::default());
        let (files, work) = (locked.clone(), progress.clone());
        let task = thread::Builder::new().spawn(move || {
            let result = scan.run(&files, &work);
            (scan, result)
        })?;
        Ok(Self {
            locked,
            progress,
            task,
        })
    }
    pub fn done(&self) -> bool {
        self.task.is_finished()
    }
    pub fn cancel(&self, id: i64) {
        if self.locked.disk.id == id {
            self.progress.cancel.store(true, Ordering::Release);
        }
    }
    pub fn progress(&self) -> Value {
        json!({"id":self.locked.disk.id,"checked":self.progress.checked.load(Ordering::Relaxed)})
    }
    pub fn finish(self, store: &Store, stop: bool) -> Result<()> {
        let disk = &self.locked.disk;
        if stop {
            self.cancel(disk.id);
        }
        let (scan, result) = self
            .task
            .join()
            .map_err(|_| anyhow::anyhow!("Integrity worker stopped"))?;
        let checked = self.progress.checked.load(Ordering::Relaxed);
        let mut entry = Entry::get(&store.db, disk)?;
        let result = result.and_then(|diff| {
            self.locked.check(store)?;
            ensure!(
                checked == disk.gib * storage::GIB
                    && private(&scan.file)? == scan.original
                    && private(&scan.anchor.open(disk)?)? == scan.original,
                INVALID
            );
            Ok(diff)
        });
        if self.progress.cancel.load(Ordering::Acquire) || result.is_err() {
            if scan.create {
                scan.anchor.remove(disk);
            }
            return entry.save(
                &store.db,
                disk,
                if self.progress.cancel.load(Ordering::Acquire) {
                    "cancelled"
                } else {
                    "unverified"
                },
                checked,
            );
        }
        let diff = result?;
        let mut updated = scan.anchor;
        updated.stamp = scan.original;
        let old = entry.anchor.replace(updated);
        if scan.create {
            entry.stale = None;
            entry.differences = 0;
            entry.offsets.clear();
            entry.save(&store.db, disk, "recorded", checked)?;
            if let Some(a) = old {
                a.remove(disk);
            }
        } else {
            if diff.count > 0 {
                entry.differences = diff.count;
                entry.offsets = diff.offsets;
            }
            entry.save(
                &store.db,
                disk,
                if diff.count == 0 {
                    "matched"
                } else {
                    "mismatch"
                },
                checked,
            )?;
        }
        Ok(())
    }
}
