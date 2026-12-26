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
    let fresh = match database.symlink_metadata() {
        Ok(m) => {
            ensure!(
                m.is_file()
                    && m.len() > 0
                    && m.nlink() == 1
                    && m.uid() == unsafe { libc::geteuid() },
                "Invalid database"
            );
            false
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            for (id, _) in &ids {
                ensure!(
                    matches!(root(id)?.join(".tgtdock").symlink_metadata(), Err(e) if e.kind() == std::io::ErrorKind::NotFound),
                    "Existing storage without configuration; restore /config"
                );
            }
            ensure!(
                fs::read_dir(home)?.next().is_none(),
                "Missing database; restore /config"
            );
            File::create_new(&database)?;
            true
        }
        Err(e) => return Err(e.into()),
    };
    let db = Connection::open_with_flags(
        database,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE | rusqlite::OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )?;
    if !fresh {
        crate::lifecycle::validate(&db)?;
    }
    db.execute_batch("PRAGMA synchronous=FULL;
        CREATE TABLE IF NOT EXISTS admin (id INTEGER PRIMARY KEY CHECK(id=1), hash TEXT NOT NULL);
        CREATE TABLE IF NOT EXISTS locations (id TEXT PRIMARY KEY, marker TEXT UNIQUE NOT NULL);
        CREATE TABLE IF NOT EXISTS snapshots (id TEXT PRIMARY KEY, disk TEXT NOT NULL, data TEXT NOT NULL);
        CREATE TABLE IF NOT EXISTS integrity (disk TEXT PRIMARY KEY, data TEXT NOT NULL);
        CREATE TABLE IF NOT EXISTS reserves (location TEXT PRIMARY KEY, marker TEXT NOT NULL, token TEXT NOT NULL, device INTEGER NOT NULL, inode INTEGER NOT NULL, phase TEXT NOT NULL, released INTEGER NOT NULL DEFAULT 0);
        CREATE TABLE IF NOT EXISTS disks (id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT UNIQUE COLLATE NOCASE, data TEXT NOT NULL, secret TEXT NOT NULL);")?;
    crate::lifecycle::init(&db, fresh)?;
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

pub const MIB: u64 = 1 << 20;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Pressure {
    #[default]
    Normal,
    Warning,
    Critical,
}
impl Pressure {
    fn update(self, free: u64, total: u64) -> Self {
        let percent = u128::from(free) * 100;
        let total = u128::from(total);
        if free <= 64 * MIB || (self == Self::Critical && free <= 72 * MIB) {
            Self::Critical
        } else if free <= 80 * MIB
            || percent < 10 * total
            || (self != Self::Normal && (free <= 88 * MIB || percent <= 12 * total))
        {
            Self::Warning
        } else {
            Self::Normal
        }
    }
}

pub fn space(dir: &File) -> Result<(u64, u64)> {
    let mut info = std::mem::MaybeUninit::<libc::statvfs>::uninit();
    if unsafe { libc::fstatvfs(dir.as_raw_fd(), info.as_mut_ptr()) } != 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    let s = unsafe { info.assume_init() };
    ensure!(
        s.f_bavail <= s.f_blocks && s.f_frsize > 0 && s.f_blocks > 0,
        "Storage offline"
    );
    let bytes = |blocks: u64| blocks.checked_mul(s.f_frsize).context("Storage offline");
    Ok((bytes(s.f_bavail)?, bytes(s.f_blocks)?))
}

pub fn filesystem(file: &File) -> Result<libc::c_long> {
    let mut info = std::mem::MaybeUninit::<libc::statfs>::uninit();
    if unsafe { libc::fstatfs(file.as_raw_fd(), info.as_mut_ptr()) } != 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(unsafe { info.assume_init() }.f_type)
}

#[derive(Default, Serialize)]
pub struct Location {
    pub id: String,
    pub free: Option<u64>,
    pub total: Option<u64>,
    pub reclaim: bool,
    pub sparse: bool,
    pub read_only: bool,
    pub pressure: Pressure,
    pub release_only: bool,
    pub independent: bool,
    #[serde(skip)]
    pub(crate) marker: String,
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
        ensure!(!self.release_only, "Storage offline");
        self.reserve_dir()
    }
    pub(crate) fn reserve_dir(&self) -> Result<&File> {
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
    pub fn budget(&self) -> Result<u64> {
        let (free, total) = space(self.locked_dir()?)?;
        ensure!(
            self.pressure.update(free, total) != Pressure::Critical,
            "Insufficient storage space"
        );
        Ok(free)
    }
    pub fn refresh(&mut self) {
        self.free = None;
        self.total = None;
        self.read_only = mounts().is_ok_and(|m| m.iter().any(|(id, rw)| id == &self.id && !rw));
        if let Ok((free, total)) = self.reserve_dir().and_then(space) {
            self.pressure = self.pressure.update(free, total);
            self.free = Some(free);
            self.total = Some(total);
        }
    }
    pub fn reprobe(&mut self) -> Result<()> {
        let (sparse, reclaim) = probe(&directory(self.reserve_dir()?))?;
        self.sparse = sparse;
        self.reclaim = reclaim;
        self.release_only = false;
        Ok(())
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
                loc._lock = Some(lock);
                if let Err(e) = loc.reprobe() {
                    if e.downcast_ref::<std::io::Error>()
                        .and_then(|e| e.raw_os_error())
                        == Some(libc::ENOSPC)
                    {
                        loc.release_only = true;
                    } else {
                        loc._lock = None;
                    }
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
        // Only combine capacities on distinct direct filesystems. Pool and FUSE
        // mappings can report the same free blocks through different devices.
        let devices: Vec<_> = result
            .iter()
            .map(|loc| {
                let dir = loc.reserve_dir().ok()?;
                Some((dir.metadata().ok()?.dev(), filesystem(dir).ok()?))
            })
            .collect();
        for (loc, device) in result.iter_mut().zip(&devices) {
            if let Some((dev, libc::EXT4_SUPER_MAGIC | libc::XFS_SUPER_MAGIC | libc::TMPFS_MAGIC)) =
                device
            {
                loc.independent = devices
                    .iter()
                    .flatten()
                    .filter(|(other, _)| other == dev)
                    .count()
                    == 1;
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
    if !m.is_file()
        || m.nlink() != 1
        || m.uid() != unsafe { libc::geteuid() }
        || m.ino() != d.inode
        || m.len() != d.gib * GIB
    {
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
    fn capacity_hysteresis() {
        use Pressure::*;
        for (initial, mib, total, expected) in [
            (Normal, 80, 160, Warning),
            (Warning, 88, 160, Warning),
            (Warning, 89, 160, Normal),
            (Normal, 64, 160, Critical),
            (Critical, 72, 160, Critical),
            (Critical, 73, 160, Warning),
            (Normal, 99, 1000, Warning),
            (Normal, 100, 1000, Normal),
            (Warning, 120, 1000, Warning),
            (Warning, 121, 1000, Normal),
        ] {
            assert_eq!(initial.update(mib * MIB, total * MIB), expected);
        }
    }
    #[test]
    fn isolated_probe() {
        let d = tempfile::tempdir().unwrap();
        assert!(probe(d.path()).unwrap().0);
        assert_eq!(d.path().read_dir().unwrap().count(), 0);
    }
}
