use crate::{
    Store, engine,
    storage::{self, directory},
    token,
};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    ffi::CString,
    fs::{self, File, Metadata, OpenOptions},
    os::unix::{
        fs::{FileExt, MetadataExt, OpenOptionsExt},
        io::AsRawFd,
    },
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
};

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Action {
    Quarantine,
    Restore,
    Purge,
}

// Include nanosecond change time: a same-size rewrite invalidates the scan too.
pub(crate) type Stamp = (u64, u64, u64, i64, i64, i64, i64);
pub(crate) fn stamp(m: &Metadata) -> Stamp {
    (
        m.dev(),
        m.ino(),
        m.len(),
        m.mtime(),
        m.mtime_nsec(),
        m.ctime(),
        m.ctime_nsec(),
    )
}

#[derive(Serialize)]
struct Row {
    id: String,
    location: String,
    name: String,
    disk: Option<String>,
    quarantined: bool,
    size: u64,
    allocated: u64,
    group: Option<usize>,
    #[serde(skip)]
    dir: Arc<File>,
    #[serde(skip)]
    stamp: Stamp,
}

// Address entries relative to the locked directory, never a path from the client.

impl Row {
    fn filename(&self, held: bool) -> String {
        if held {
            format!(".tdq-{:016x}-{}", self.stamp.1, self.name)
        } else {
            self.name.clone()
        }
    }
    fn check(&self) -> Result<()> {
        let m = directory(&self.dir)
            .join(self.filename(self.quarantined))
            .symlink_metadata()?;
        ensure!(
            stamp(&m) == self.stamp && m.is_file() && m.nlink() == 1,
            "Image changed. Scan again."
        );
        Ok(())
    }
    fn open(&self) -> Result<File> {
        let f = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(directory(&self.dir).join(self.filename(self.quarantined)))?;
        ensure!(
            stamp(&f.metadata()?) == self.stamp,
            "Image changed. Scan again."
        );
        f.try_lock().context("Image in use. Scan again.")?;
        Ok(f)
    }
}

#[derive(Default, Serialize)]
struct Inventory {
    rows: Vec<Row>,
    skipped: usize,
    unavailable: Vec<String>,
    compared: bool,
}

fn inventory(store: &Store) -> Result<Inventory> {
    let disks = store.all()?;
    let live = engine::verified_targets(&disks)?;
    let active: Vec<_> = live
        .lines()
        .filter_map(|line| line.trim().strip_prefix("Backing store path: "))
        .collect();
    let snapshots = crate::snapshot::protected(&store.db)?;
    let mut result = Inventory::default();
    for loc in &store.locations {
        let Ok(lock) = loc.locked_dir() else {
            result.unavailable.push(loc.id.clone());
            continue;
        };
        let dir = Arc::new(lock.try_clone()?);
        let root = storage::root(&loc.id)?.join(".tgtdock");
        for entry in fs::read_dir(directory(&dir))? {
            let entry = entry?;
            let filename = entry.file_name();
            let Some(filename) = filename.to_str() else {
                result.skipped += 1;
                continue;
            };
            if !filename.ends_with(".raw") {
                continue;
            }
            let m = entry.path().symlink_metadata()?;
            let prefix = format!(".tdq-{:016x}-", m.ino());
            let name = filename.strip_prefix(&prefix).unwrap_or(filename);
            let held = filename != name;
            let path = root.join(filename);
            let original = root.join(name);
            let owner = disks.iter().find(|d| d.path() == original);
            if !m.is_file()
                || snapshots.contains(&(m.dev(), m.ino()))
                || disks.iter().filter_map(|d| d.split.as_ref()).any(|layout| {
                    layout
                        .parts
                        .iter()
                        .any(|p| p.location == loc.id && p.inode == m.ino())
                })
                || m.nlink() != 1
                || m.uid() != unsafe { libc::geteuid() }
                || name.starts_with('.')
                || name.chars().any(char::is_control)
                || name.len() + prefix.len() > 255
                || active.iter().any(|p| std::path::Path::new(p) == path)
                || disks.iter().any(|d| {
                    d.location != loc.id
                        && (d.inode == m.ino() || d.path().file_name().is_some_and(|n| n == name))
                        && (!store
                            .locations
                            .iter()
                            .any(|other| other.id == d.location && other.locked_dir().is_ok())
                            || storage::image(d).is_err())
                })
                || disks.iter().any(|d| {
                    d.location == loc.id && d.inode == m.ino() && owner.is_none_or(|o| o.id != d.id)
                })
                || owner.is_some_and(|d| held || d.phase != "offline" || storage::image(d).is_err())
            {
                result.skipped += 1;
                continue;
            }
            let row = Row {
                id: token(),
                location: loc.id.clone(),
                name: name.to_owned(),
                disk: owner.map(|d| d.name.clone()),
                quarantined: held,
                size: m.len(),
                allocated: m.blocks() * 512,
                group: None,
                dir: dir.clone(),
                stamp: stamp(&m),
            };
            if row.open().is_ok() {
                result.rows.push(row);
            } else {
                result.skipped += 1;
            }
        }
    }
    result
        .rows
        .sort_by(|a, b| (a.size, &a.location, &a.name).cmp(&(b.size, &b.location, &b.name)));
    Ok(result)
}

// Skip only holes common to both images. Unsupported filesystems get a full read.
pub(crate) fn data_offset(f: &File, pos: u64, end: u64) -> Result<u64> {
    let at = unsafe { libc::lseek(f.as_raw_fd(), pos as libc::off_t, libc::SEEK_DATA) };
    if at >= 0 {
        return Ok(at as u64);
    }
    let err = std::io::Error::last_os_error();
    match err.raw_os_error() {
        Some(libc::ENXIO) => Ok(end),
        Some(libc::EINVAL | libc::EOPNOTSUPP) => Ok(pos),
        _ => Err(err.into()),
    }
}

fn compare(mut items: Inventory, cancel: Arc<AtomicBool>) -> Result<Inventory> {
    let mut buf = vec![0u8; 2 << 20];
    let (left, right) = buf.split_at_mut(1 << 20);
    let mut group = 0;
    let rows = &mut items.rows;
    for i in 0..rows.len() {
        if rows[i].quarantined || rows[i].group.is_some() {
            continue;
        }
        let end = rows[i].size;
        for j in i + 1..rows.len() {
            ensure!(!cancel.load(Ordering::Relaxed), "Scan cancelled");
            if rows[j].size != end {
                break;
            }
            if rows[j].quarantined || rows[j].group.is_some() {
                continue;
            }
            let (a, b) = (rows[i].open()?, rows[j].open()?);
            let mut pos = 0;
            while pos < end {
                ensure!(!cancel.load(Ordering::Relaxed), "Scan cancelled");
                pos = data_offset(&a, pos, end)?.min(data_offset(&b, pos, end)?);
                ensure!(pos <= end, "Image changed. Scan again.");
                if pos == end {
                    break;
                }
                let n = (end - pos).min(left.len() as u64) as usize;
                a.read_exact_at(&mut left[..n], pos)?;
                b.read_exact_at(&mut right[..n], pos)?;
                if left[..n] != right[..n] {
                    break;
                }
                pos += n as u64;
            }
            if pos == end {
                if rows[i].group.is_none() {
                    group += 1;
                    rows[i].group = Some(group);
                }
                rows[j].group = rows[i].group;
            }
        }
    }
    for row in rows {
        row.check()?;
    }
    items.compared = true;
    Ok(items)
}

#[derive(Default)]
pub struct Scan {
    ready: Option<Inventory>,
    job: Option<JoinHandle<Result<Inventory>>>,
    cancel: Arc<AtomicBool>,
}
impl Drop for Scan {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
        if let Some(job) = self.job.take() {
            let _ = job.join();
        }
    }
}
impl Scan {
    pub fn comparing(&self) -> bool {
        self.job.as_ref().is_some_and(|job| !job.is_finished())
    }
    pub fn start(&mut self, store: &Store, full: bool) -> Result<Value> {
        if full && self.job.is_some() {
            return self.results();
        }
        *self = Self::default();
        let items = inventory(store)?;
        if full {
            let flag = self.cancel.clone();
            self.job = Some(thread::Builder::new().spawn(move || compare(items, flag))?);
        } else {
            self.ready = Some(items);
        }
        self.results()
    }
    pub fn results(&mut self) -> Result<Value> {
        if let Some(job) = &self.job {
            if !job.is_finished() {
                return Ok(json!({"scanning": true}));
            }
            let handle = self.job.take().unwrap();
            self.ready = Some(
                handle
                    .join()
                    .map_err(|_| anyhow::anyhow!("Comparison failed"))??,
            );
        }
        Ok(serde_json::to_value(
            self.ready
                .as_ref()
                .context("Scan again to refresh the file list.")?,
        )?)
    }
    pub fn cleanup(
        &mut self,
        store: &Store,
        id: &str,
        action: Action,
        confirm: Option<&str>,
    ) -> Result<Value> {
        let selected = self
            .ready
            .as_ref()
            .and_then(|r| r.rows.iter().find(|f| f.id == id))
            .context("Selection expired. Scan again.")?;
        ensure!(selected.disk.is_none(), "Registered images are protected");
        let current = inventory(store)?;
        let row = current
            .rows
            .iter()
            .find(|r| {
                r.location == selected.location
                    && r.name == selected.name
                    && r.quarantined == selected.quarantined
                    && r.stamp == selected.stamp
                    && r.disk.is_none()
            })
            .context("Image changed or is no longer eligible. Scan again.")?;
        let _file = row.open()?;
        row.check()?;
        let from = row.filename(row.quarantined);
        match action {
            Action::Purge => {
                ensure!(
                    row.quarantined && confirm == Some(&row.name),
                    "Type the quarantined filename to delete it"
                );
                fs::remove_file(directory(&row.dir).join(from))?;
            }
            Action::Quarantine | Action::Restore => {
                ensure!(
                    row.quarantined == matches!(action, Action::Restore),
                    "Invalid image state"
                );
                let to = CString::new(row.filename(!row.quarantined))?;
                let from = CString::new(from)?;
                let fd = row.dir.as_raw_fd();
                if unsafe {
                    libc::renameat2(fd, from.as_ptr(), fd, to.as_ptr(), libc::RENAME_NOREPLACE)
                } != 0
                {
                    bail!(
                        "Cannot move image without overwriting: {}",
                        std::io::Error::last_os_error()
                    );
                }
            }
        }
        self.ready = None;
        row.dir
            .sync_all()
            .context("Directory sync failed. Check storage and scan again.")?;
        Ok(json!({"ok": true}))
    }
}
