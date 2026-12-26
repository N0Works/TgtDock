//! Offline Reflinks. Only complete, revalidated sets participate in a restore.
use crate::{
    Disk, Store,
    images::{Stamp, stamp},
    integrity::{self, Offline, Progress, fingerprint},
    storage, token,
};
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    ffi::CString,
    fs::{File, OpenOptions},
    io,
    os::unix::{
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawFd,
    },
    sync::{Arc, atomic::Ordering},
    thread::{self, JoinHandle},
};

const INVALID: &str = "Snapshot identity or contents changed";
const UNSUPPORTED: &str = "Reflink unavailable or insufficient space";

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "lowercase", deny_unknown_fields)]
pub enum Request {
    Create {
        id: i64,
    },
    Verify {
        id: i64,
        snapshot: String,
    },
    Delete {
        id: i64,
        snapshot: String,
        confirm: String,
        confirm_id: String,
    },
    Restore {
        id: i64,
        snapshot: String,
        confirm: String,
        confirm_id: String,
    },
}

#[derive(Clone, Serialize, Deserialize)]
struct Part {
    location: String,
    key: String,
    device: u64,
    inode: u64,
    len: u64,
    modified: (i64, i64),
    hash: [u8; 32],
}

#[derive(Serialize, Deserialize)]
struct Set {
    version: u8,
    bytes: u64,
    id: String,
    disk: String,
    at: String,
    state: String,
    recovery: bool,
    parts: Vec<Part>,
    // Before any exchange, record both identities in the recovery set.
    original: Option<Vec<Part>>,
}

fn shape(d: &Disk) -> Vec<(&str, &str, u64)> {
    match &d.split {
        Some(layout) => layout
            .parts
            .iter()
            .map(|p| (p.location.as_str(), p.key.as_str(), p.gib * storage::GIB))
            .collect(),
        None => vec![(&d.location, &d.key, d.gib * storage::GIB)],
    }
}

fn now() -> String {
    chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now())
        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

impl Set {
    fn new(d: &Disk, recovery: bool) -> Self {
        Self {
            version: 1,
            bytes: d.gib * storage::GIB,
            id: token(),
            disk: d.key.clone(),
            at: now(),
            state: "creating".into(),
            recovery,
            parts: vec![],
            original: None,
        }
    }
    fn load(db: &Connection, d: &Disk, id: &str) -> Result<Self> {
        let data: String = db
            .query_row(
                "SELECT data FROM snapshots WHERE disk=? AND id=?",
                params![d.key, id],
                |r| r.get(0),
            )
            .context(INVALID)?;
        let set: Self = serde_json::from_str(&data).context(INVALID)?;
        ensure!(
            set.version == 1
                && set.disk == d.key
                && set.id == id
                && id.len() == 32
                && id.bytes().all(|b| b.is_ascii_hexdigit()),
            INVALID
        );
        let layout = shape(d);
        ensure!(
            !set.parts.is_empty() && set.parts.len() <= layout.len(),
            INVALID
        );
        for (p, (loc, key, len)) in set.parts.iter().zip(layout) {
            ensure!(
                p.location == loc
                    && p.key == key
                    && p.len > 0
                    && p.len <= len
                    && p.len.is_multiple_of(storage::GIB)
                    && p.inode != 0,
                INVALID
            );
        }
        ensure!(
            set.parts.iter().map(|p| p.len).sum::<u64>() == set.bytes,
            INVALID
        );
        Ok(set)
    }
    fn insert(&self, db: &Connection) -> Result<()> {
        db.execute(
            "INSERT INTO snapshots VALUES(?,?,?)",
            params![self.id, self.disk, serde_json::to_string(self)?],
        )?;
        Ok(())
    }
    fn save(&mut self, db: &Connection, state: &str) -> Result<()> {
        self.state = state.into();
        ensure!(
            db.execute(
                "UPDATE snapshots SET data=? WHERE disk=? AND id=?",
                params![serde_json::to_string(&self)?, self.disk, self.id]
            )? == 1,
            INVALID
        );
        Ok(())
    }
    fn name(&self, i: usize) -> String {
        format!(".snapshot-{}-{i}", self.id)
    }
    fn open(&self, store: &Store, i: usize) -> Result<File> {
        let p = &self.parts[i];
        let dir = store.loc(&p.location)?.locked_dir()?;
        let f = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(storage::directory(dir).join(self.name(i)))
            .context(INVALID)?;
        p.check(&f, 1)?;
        Ok(f)
    }
    fn delete(mut self, store: &Store, offline: &Offline) -> Result<()> {
        ensure!(
            (self.original.is_none() || matches!(self.state.as_str(), "creating" | "deleting"))
                && matches!(
                    self.state.as_str(),
                    "ready" | "verified" | "creating" | "checking" | "review" | "deleting"
                ),
            INVALID
        );
        let mut files = vec![];
        for (i, p) in self.parts.iter().enumerate() {
            let dir = store.loc(&p.location)?.locked_dir()?;
            let path = storage::directory(dir).join(self.name(i));
            if matches!(self.state.as_str(), "creating" | "deleting")
                && matches!(path.symlink_metadata(),Err(e) if e.kind()==io::ErrorKind::NotFound)
            {
                continue;
            }
            let f = self.open(store, i)?;
            f.try_lock().context(INVALID)?;
            files.push((i, f));
        }
        offline.check(store)?;
        self.save(&store.db, "deleting")?;
        for (i, f) in files {
            let dir = store.loc(&self.parts[i].location)?.locked_dir()?;
            self.parts[i].check(&f, 1)?;
            self.open(store, i)?;
            let name = CString::new(self.name(i))?;
            if unsafe { libc::unlinkat(dir.as_raw_fd(), name.as_ptr(), 0) } != 0 {
                return Err(io::Error::last_os_error().into());
            }
            dir.sync_all()?;
        }
        store.db.execute(
            "DELETE FROM snapshots WHERE disk=? AND id=?",
            params![self.disk, self.id],
        )?;
        Ok(())
    }
}

impl Part {
    fn describe(location: &str, key: &str, f: &File) -> Result<Self> {
        let m = f.metadata()?;
        Ok(Self {
            location: location.into(),
            key: key.into(),
            device: m.dev(),
            inode: m.ino(),
            len: m.len(),
            modified: (m.mtime(), m.mtime_nsec()),
            hash: [0; 32],
        })
    }
    fn check(&self, f: &File, links: u64) -> Result<()> {
        let m = f.metadata()?;
        ensure!(
            m.is_file()
                && m.uid() == unsafe { libc::geteuid() }
                && m.nlink() == links
                && (m.dev(), m.ino(), m.len(), m.mtime(), m.mtime_nsec())
                    == (
                        self.device,
                        self.inode,
                        self.len,
                        self.modified.0,
                        self.modified.1
                    ),
            INVALID
        );
        Ok(())
    }
}

pub fn protected(db: &Connection) -> Result<std::collections::HashSet<(u64, u64)>> {
    let mut q = db.prepare("SELECT data FROM snapshots")?;
    let mut ids = std::collections::HashSet::new();
    for row in q.query_map([], |r| r.get::<_, String>(0))? {
        let set: Set = serde_json::from_str(&row?)?;
        for p in set.parts.iter().chain(set.original.iter().flatten()) {
            ids.insert((p.device, p.inode));
        }
    }
    Ok(ids)
}

pub fn list(db: &Connection, d: &Disk) -> Result<Vec<Value>> {
    let mut q = db.prepare("SELECT id FROM snapshots WHERE disk=? ORDER BY rowid DESC")?;
    let mut result = vec![];
    for id in q.query_map([&d.key], |r| r.get::<_, String>(0))? {
        let set = Set::load(db, d, &id?)?;
        result.push(
            json!({"id":set.id,"at":set.at,"state":set.state,"size":set.bytes,"recovery":set.recovery}),
        );
    }
    Ok(result)
}

fn capacity(store: &Store, d: &Disk) -> Result<()> {
    let mut needed = HashMap::new();
    for (loc, _, _) in shape(d) {
        let storage = store.loc(loc)?;
        let group = if storage.independent {
            Some(storage.locked_dir()?.metadata()?.dev())
        } else {
            None
        };
        let total = needed.entry(group).or_insert(64u64 << 20);
        *total += 1 << 20;
        ensure!(storage.budget()? > *total, "Insufficient storage space");
    }
    Ok(())
}

fn clone_file(dir: &File, source: &File) -> Result<File> {
    // No namespace entry, even on unsupported filesystems or an interrupted clone.
    let out = OpenOptions::new()
        .read(true)
        .write(true)
        .mode(0o600)
        .custom_flags(libc::O_TMPFILE)
        .open(storage::directory(dir))
        .context(UNSUPPORTED)?;
    out.try_lock().context(INVALID)?;
    if unsafe { libc::ioctl(out.as_raw_fd(), libc::FICLONE, source.as_raw_fd()) } != 0 {
        return Err(io::Error::last_os_error()).context(UNSUPPORTED);
    }
    out.sync_all()?;
    ensure!(out.metadata()?.len() == source.metadata()?.len(), INVALID);
    Ok(out)
}

struct Work {
    offline: Offline,
    selected: Option<Set>,
    inputs: Vec<(File, Stamp)>,
    staged: Option<Set>,
    clones: Vec<File>,
}

impl Work {
    fn hash(&mut self, progress: &Progress) -> Result<()> {
        for (i, (f, _)) in self.inputs.iter().enumerate() {
            let hash = fingerprint(f, progress)?;
            if let Some(set) = &self.selected {
                ensure!(set.parts[i].hash == hash, INVALID);
            }
            if let Some(set) = &mut self.staged {
                ensure!(fingerprint(&self.clones[i], progress)? == hash, INVALID);
                set.parts[i].hash = hash;
                if let Some(old) = &mut set.original {
                    old[i].hash = fingerprint(&self.offline.files[i], progress)?;
                }
            }
        }
        Ok(())
    }
    fn check(&self, store: &Store) -> Result<()> {
        self.offline.check(store)?;
        for (i, (f, before)) in self.inputs.iter().enumerate() {
            ensure!(&stamp(&f.metadata()?) == before, INVALID);
            if let Some(s) = &self.selected {
                s.open(store, i)?;
            }
            if let Some(s) = &self.staged {
                s.parts[i].check(&self.clones[i], 0)?;
            }
        }
        Ok(())
    }
    fn commit(mut self, store: &Store) -> Result<()> {
        let Some(mut set) = self.staged.take() else {
            return self
                .selected
                .as_mut()
                .context(INVALID)?
                .save(&store.db, "verified");
        };
        capacity(store, &self.offline.disk)?;
        // Anchor the complete identity map before the first link becomes visible.
        set.insert(&store.db)?;
        for (i, file) in self.clones.iter().enumerate() {
            let dir = store.loc(&set.parts[i].location)?.locked_dir()?;
            let source = CString::new(format!("/proc/self/fd/{}", file.as_raw_fd()))?;
            let name = CString::new(set.name(i))?;
            if unsafe {
                libc::linkat(
                    libc::AT_FDCWD,
                    source.as_ptr(),
                    dir.as_raw_fd(),
                    name.as_ptr(),
                    libc::AT_SYMLINK_FOLLOW,
                )
            } != 0
            {
                return Err(io::Error::last_os_error().into());
            }
            file.sync_all()?;
            dir.sync_all()?;
            set.open(store, i)?;
        }
        self.check(store)?;
        for i in 0..set.parts.len() {
            set.open(store, i)?;
        }
        if !set.recovery {
            return set.save(&store.db, "ready");
        }
        let disk = &mut self.offline.disk;
        let tx = store.db.unchecked_transaction()?;
        self.selected
            .as_mut()
            .context(INVALID)?
            .save(&tx, "verified")?;
        integrity::invalidate(&tx, disk, "restore")?;
        disk.save(&tx, "restoring")?;
        set.save(&tx, "restoring")?;
        tx.commit()?;
        let old = set.original.as_ref().context(INVALID)?;
        for (i, p) in old.iter().enumerate() {
            let dir = store.loc(&p.location)?.locked_dir()?;
            let suffix = if disk.split.is_some() { "part" } else { "raw" };
            let name = format!("{}.{suffix}", p.key);
            let active = || {
                OpenOptions::new()
                    .read(true)
                    .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
                    .open(storage::directory(dir).join(&name))
            };
            let live = CString::new(name.as_str())?;
            let staged = CString::new(set.name(i))?;
            p.check(&self.offline.files[i], 1)?;
            p.check(&active()?, 1)?;
            set.open(store, i)?;
            let fd = dir.as_raw_fd();
            if unsafe {
                libc::renameat2(
                    fd,
                    live.as_ptr(),
                    fd,
                    staged.as_ptr(),
                    libc::RENAME_EXCHANGE,
                )
            } != 0
            {
                return Err(io::Error::last_os_error().into());
            }
            self.offline.files[i].sync_all()?;
            self.clones[i].sync_all()?;
            dir.sync_all()?;
            set.parts[i].check(&active()?, 1)?;
            let backup = OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
                .open(storage::directory(dir).join(set.name(i)))?;
            p.check(&backup, 1)?;
            if let Some(layout) = &mut disk.split {
                layout.parts[i].inode = set.parts[i].inode;
            } else {
                disk.inode = set.parts[i].inode;
            }
        }
        for (p, live) in set.parts.iter().zip(store.pieces(disk)?) {
            p.check(&live.file, 1)?;
        }
        set.parts = set.original.take().context(INVALID)?;
        for i in 0..set.parts.len() {
            set.open(store, i)?;
        }
        let tx = store.db.unchecked_transaction()?;
        disk.save(&tx, "offline")?;
        set.save(&tx, "ready")?;
        tx.commit()?;
        Ok(())
    }
}

pub struct Job {
    id: i64,
    progress: Arc<Progress>,
    task: JoinHandle<(Work, Result<()>)>,
}
impl Job {
    pub fn start(store: &Store, request: Request) -> Result<Option<Self>> {
        let id = match &request {
            Request::Create { id }
            | Request::Verify { id, .. }
            | Request::Delete { id, .. }
            | Request::Restore { id, .. } => *id,
        };
        let offline = Offline::lock(store, id)?;
        let disk = &offline.disk;
        let restoring = matches!(request, Request::Restore { .. });
        let mut selected = match request {
            Request::Create { .. } => None,
            Request::Verify { snapshot, .. } => Some(Set::load(&store.db, disk, &snapshot)?),
            Request::Delete {
                snapshot,
                confirm,
                confirm_id,
                ..
            }
            | Request::Restore {
                snapshot,
                confirm,
                confirm_id,
                ..
            } => {
                ensure!(
                    confirm == disk.name && confirm_id == snapshot,
                    "Confirm disk and snapshot ID"
                );
                let set = Set::load(&store.db, disk, &snapshot)?;
                if !restoring {
                    set.delete(store, &offline)?;
                    return Ok(None);
                }
                Some(set)
            }
        };
        if selected.is_none() || restoring {
            capacity(store, disk)?;
        }
        let mut inputs = vec![];
        if let Some(set) = &mut selected {
            ensure!(
                set.original.is_none()
                    && (matches!(set.state.as_str(), "ready" | "verified")
                        || !restoring && matches!(set.state.as_str(), "review" | "checking")),
                INVALID
            );
            if restoring {
                let layout = shape(disk);
                ensure!(
                    layout.len() == set.parts.len()
                        && set
                            .parts
                            .iter()
                            .zip(layout)
                            .all(|(p, (_, _, n))| p.len == n),
                    "Snapshot layout differs from current disk"
                );
            }
            set.save(&store.db, "review")?;
            for i in 0..set.parts.len() {
                let f = set.open(store, i)?;
                f.try_lock().context(INVALID)?;
                inputs.push((f, set.parts[i].clone()));
            }
        } else {
            for ((loc, key, _), f) in shape(disk).into_iter().zip(&offline.files) {
                inputs.push((f.try_clone()?, Part::describe(loc, key, f)?));
            }
        }
        let mut clones = vec![];
        let mut staged = None;
        if selected.is_none() || restoring {
            let mut set = Set::new(disk, restoring);
            let mut originals = vec![];
            for (i, (source, p)) in inputs.iter().enumerate() {
                let f = clone_file(store.loc(&p.location)?.locked_dir()?, source)?;
                set.parts.push(Part::describe(&p.location, &p.key, &f)?);
                if restoring {
                    originals.push(Part::describe(&p.location, &p.key, &offline.files[i])?);
                }
                clones.push(f);
            }
            if restoring {
                set.original = Some(originals);
            }
            staged = Some(set);
        } else if let Some(s) = &mut selected {
            s.save(&store.db, "checking")?;
        }
        let inputs = inputs
            .into_iter()
            .map(|(f, _)| {
                let s = stamp(&f.metadata()?);
                Ok((f, s))
            })
            .collect::<Result<_>>()?;
        let mut work = Work {
            offline,
            selected,
            inputs,
            staged,
            clones,
        };
        let progress = Arc::new(Progress::default());
        let track = progress.clone();
        let task = thread::Builder::new().spawn(move || {
            let result = work.hash(&track);
            (work, result)
        })?;
        Ok(Some(Self { id, progress, task }))
    }
    pub fn progress(&self) -> Value {
        json!({"id":self.id,"snapshot":true,"checked":self.progress.checked.load(Ordering::Relaxed)})
    }
    pub fn done(&self) -> bool {
        self.task.is_finished()
    }
    pub fn cancel(&self, id: i64) {
        if id == self.id {
            self.progress.cancel.store(true, Ordering::Release);
        }
    }
    pub fn finish(self, store: &Store, stop: bool) -> Result<()> {
        if stop {
            self.cancel(self.id);
        }
        let (mut work, result) = self
            .task
            .join()
            .map_err(|_| anyhow::anyhow!("Snapshot worker stopped"))?;
        if result.is_err()
            || self.progress.cancel.load(Ordering::Acquire)
            || work.check(store).is_err()
        {
            if let Some(set) = &mut work.selected {
                set.save(&store.db, "review")?;
            }
            store.events.send("snapshot", self.id, "-");
            return Ok(());
        }
        work.commit(store)
            .inspect_err(|_| store.events.send("snapshot", self.id, "-"))
    }
}
