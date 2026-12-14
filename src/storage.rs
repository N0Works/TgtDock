use crate::{Disk, token};
use anyhow::{Context, Result, bail, ensure};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use std::{
    fs::{self, File, OpenOptions},
    io::Write,
    os::unix::{
        fs::{FileTypeExt, MetadataExt, OpenOptionsExt},
        io::AsRawFd,
        net::UnixStream,
    },
    path::{Path, PathBuf},
};

pub const GIB: u64 = 1 << 30;
pub const CONFIG: &str = "/config/.tgtdock";

pub fn identifier(s: &str) -> bool {
    (1..=48).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

pub fn root(id: &str) -> Result<PathBuf> {
    ensure!(identifier(id), "Invalid location");
    Ok(if id == "default" {
        PathBuf::from("/disks")
    } else {
        Path::new("/disks").join(id)
    })
}

fn mounts() -> Result<Vec<(String, bool)>> {
    let text = fs::read_to_string("/proc/self/mountinfo")?;
    let mut seen = Vec::new();
    let mut ids = Vec::new();
    for line in text.lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        if f.len() < 6 {
            continue;
        }
        let dest = f[4];
        if dest != "/config"
            && dest != "/disks"
            && !dest.starts_with("/disks/")
            && !dest.starts_with("/config/")
        {
            continue;
        }
        let writable =
            f[5].split(',').any(|x| x == "rw") && !f.last().unwrap().split(',').any(|x| x == "ro");
        for &(device, source) in &seen {
            let source: &str = source;
            ensure!(
                device != f[2]
                    || !(Path::new(source).starts_with(f[3])
                        || Path::new(f[3]).starts_with(source)),
                "Overlapping storage mounts"
            );
        }
        seen.push((f[2], f[3]));
        if dest == "/config" {
            ensure!(writable, "Read-only configuration mount");
            continue;
        }
        let id = if dest == "/disks" {
            "default"
        } else {
            dest.strip_prefix("/disks/")
                .context("Unexpected nested mount")?
        };
        ensure!(
            root(id)? == Path::new(dest) && !ids.iter().any(|(i, _)| i == id),
            "Invalid storage mapping"
        );
        ids.push((id.to_owned(), writable));
    }
    ensure!(
        seen.len() == ids.len() + 1 && ids.iter().any(|(id, _)| id == "default"),
        "Map /config and /disks as separate mounts"
    );
    Ok(ids)
}

fn private(path: &Path) -> Result<()> {
    if !path.try_exists()? {
        fs::create_dir(path)?;
    }
    let m = path.symlink_metadata()?;
    ensure!(
        m.is_dir() && m.uid() == unsafe { libc::geteuid() } && m.mode() & 0o077 == 0,
        "Expected a private directory owned by the service"
    );
    Ok(())
}

const SOCKET: &str = "/tmp/tgtdock/control.0";

pub fn control_lock() -> Result<File> {
    let dir = Path::new("/tmp/tgtdock");
    private(dir)?;
    let lock = File::open(dir)?;
    lock.try_lock().context("TGT control directory in use")?;
    clear_socket()?;
    Ok(lock)
}

// tgtd unlinks the path before binding. Only remove a stale, owned socket.
pub fn clear_socket() -> Result<()> {
    match fs::symlink_metadata(SOCKET) {
        Ok(m) => ensure!(
            m.file_type().is_socket()
                && m.uid() == unsafe { libc::geteuid() }
                && matches!(UnixStream::connect(SOCKET), Err(e) if e.kind() == std::io::ErrorKind::ConnectionRefused),
            "Unexpected or active TGT control socket"
        ),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e.into()),
    }
    fs::remove_file(SOCKET)?;
    Ok(())
}

pub fn state() -> Result<(Connection, File)> {
    let ids = mounts()?;
    let home = Path::new(CONFIG);
    private(home)?;
    let lock = File::open(home)?;
    lock.try_lock().context("Configuration already in use")?;
    let database = home.join("state.sqlite");
    if !database.try_exists()? {
        for (id, _) in &ids {
            ensure!(
                !root(id)?.join(".tgtdock").try_exists()?,
                "Existing storage without configuration; restore /config"
            );
        }
    } else {
        ensure!(database.symlink_metadata()?.is_file(), "Invalid database");
    }
    let db = Connection::open(database)?;
    db.execute_batch("PRAGMA synchronous=FULL;
        CREATE TABLE IF NOT EXISTS admin (id INTEGER PRIMARY KEY CHECK(id=1), hash TEXT NOT NULL);
        CREATE TABLE IF NOT EXISTS locations (id TEXT PRIMARY KEY, marker TEXT UNIQUE NOT NULL);
        CREATE TABLE IF NOT EXISTS disks (id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT UNIQUE COLLATE NOCASE, data TEXT NOT NULL, secret TEXT NOT NULL);")?;
    crate::dedup::init_schedule(&db)?;
    for (id, writable) in ids {
        if !writable {
            continue;
        }
        if db
            .query_row("SELECT 1 FROM locations WHERE id=?", [&id], |_| Ok(()))
            .optional()?
            .is_some()
        {
            continue;
        }
        let path = root(&id)?.join(".tgtdock");
        ensure!(!path.try_exists()?, "Refusing unmanaged image directory");
        private(&path)?;
        let marker = token();
        let mut file = File::create_new(path.join("identity"))?;
        file.write_all(marker.as_bytes())?;
        file.sync_all()?;
        sync_dir(&path)?;
        db.execute("INSERT INTO locations VALUES (?,?)", params![id, marker])?;
    }
    Ok((db, lock))
}

pub fn sync_dir(path: &Path) -> Result<()> {
    File::open(path)?.sync_all()?;
    Ok(())
}

#[derive(Default, Serialize)]
pub struct Location {
    pub id: String,
    pub free: Option<u64>,
    pub total: Option<u64>,
    pub reclaim: bool,
    pub sparse: bool,
    pub read_only: bool,
    #[serde(skip)]
    marker: String,
    #[serde(skip)]
    _lock: Option<File>,
}
impl Location {
    pub fn check(&self) -> Result<PathBuf> {
        ensure!(
            mounts()?.iter().any(|(id, rw)| *rw && id == &self.id),
            "Storage missing or read-only"
        );
        let dir = root(&self.id)?.join(".tgtdock");
        ensure!(
            dir.symlink_metadata()?.is_dir()
                && dir.join("identity").symlink_metadata()?.is_file()
                && fs::read_to_string(dir.join("identity"))? == self.marker,
            "Storage identity changed"
        );
        Ok(dir)
    }
    pub fn locked_dir(&self) -> Result<&File> {
        let dir = self.check()?;
        let handle = self._lock.as_ref().context("Storage offline")?;
        let locked = handle.metadata()?;
        let current = dir.symlink_metadata()?;
        ensure!(
            current.is_dir() && (locked.dev(), locked.ino()) == (current.dev(), current.ino()),
            "Storage directory changed"
        );
        Ok(handle)
    }
    pub fn refresh(&mut self) {
        self.free = None;
        self.total = None;
        self.read_only = mounts().is_ok_and(|m| m.iter().any(|(id, rw)| id == &self.id && !rw));
        if let Ok(path) = self.check()
            && self._lock.is_some()
            && let Ok(f) = File::open(path)
        {
            let mut info = std::mem::MaybeUninit::<libc::statvfs>::uninit();
            // statvfs initializes the buffer only on success.
            if unsafe { libc::fstatvfs(f.as_raw_fd(), info.as_mut_ptr()) } == 0 {
                let s = unsafe { info.assume_init() };
                self.free = Some(s.f_bavail * s.f_frsize);
                self.total = Some(s.f_blocks * s.f_frsize);
            }
        }
    }
    pub fn load(db: &Connection) -> Result<Vec<Self>> {
        let mut q = db.prepare("SELECT id,marker FROM locations ORDER BY id")?;
        let mut result = Vec::new();
        for row in q.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))? {
            let (id, marker) = row?;
            let mut loc = Location {
                id,
                marker,
                ..Self::default()
            };
            if let Ok(dir) = loc.check() {
                let lock = File::open(&dir)?;
                lock.try_lock().context("Storage in use")?;
                if let Ok((sparse, reclaim)) = probe(&dir) {
                    loc.sparse = sparse;
                    loc.reclaim = reclaim;
                    loc._lock = Some(lock);
                }
            }
            loc.refresh();
            result.push(loc);
        }
        for (id, writable) in mounts()? {
            if !writable && !result.iter().any(|l| l.id == id) {
                result.push(Self {
                    id,
                    read_only: true,
                    ..Self::default()
                });
            }
        }
        Ok(result)
    }
}

fn probe(dir: &Path) -> Result<(bool, bool)> {
    let path = dir.join(format!(".probe-{}", token()));
    let mut f = File::create_new(&path)?;
    fs::remove_file(&path)?;
    f.set_len(16 << 20)?;
    let sparse = f.metadata()?.blocks() * 512 < 1 << 20;
    f.write_all(&vec![0x55; 1 << 20])?;
    f.sync_data()?;
    let before = f.metadata()?.blocks();
    // Only the unlinked probe is ever punched, never a managed disk.
    let rc = unsafe {
        libc::fallocate(
            f.as_raw_fd(),
            libc::FALLOC_FL_PUNCH_HOLE | libc::FALLOC_FL_KEEP_SIZE,
            0,
            1 << 20,
        )
    };
    if rc != 0 {
        let err = std::io::Error::last_os_error();
        if !matches!(
            err.raw_os_error(),
            Some(libc::EOPNOTSUPP | libc::ENOSYS | libc::EINVAL)
        ) {
            return Err(err.into());
        }
        return Ok((sparse, false));
    }
    f.sync_data()?;
    Ok((sparse, f.metadata()?.blocks() < before))
}

pub fn directory(dir: &File) -> PathBuf {
    PathBuf::from(format!("/proc/self/fd/{}", dir.as_raw_fd()))
}

pub fn image(d: &Disk) -> Result<File> {
    ensure!(d.split.is_none(), "Expected single RAW disk");
    let f = OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(d.path())?;
    let m = f.metadata()?;
    if !m.is_file() || m.nlink() != 1 || m.ino() != d.inode || m.len() != d.gib * GIB {
        bail!("Image identity or size changed");
    }
    Ok(f)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn storage_ids() {
        for s in ["../etc", ".tgtdock", "abc/def", "", "/", ",path="] {
            assert!(root(s).is_err());
        }
        assert_eq!(root("nvme").unwrap(), Path::new("/disks/nvme"));
    }
    #[test]
    fn isolated_probe() {
        let d = tempfile::tempdir().unwrap();
        assert!(probe(d.path()).unwrap().0);
        assert_eq!(d.path().read_dir().unwrap().count(), 0);
    }
}
