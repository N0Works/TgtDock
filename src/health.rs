//! One owner for engine monitoring, optional replacement and final session drain.
use crate::{Shared, Store, engine, lifecycle, storage};
use anyhow::{Context, Result, ensure};
use std::{
    fs::{self, File},
    io::Write,
    net::SocketAddrV4,
    os::{
        fd::{AsRawFd, FromRawFd},
        unix::{
            fs::{FileExt, MetadataExt},
            process::CommandExt,
        },
    },
    process::Child,
    sync::{
        atomic::Ordering,
        mpsc::{Receiver, RecvTimeoutError},
    },
    thread,
    time::{Duration, Instant},
};

const HEALTH: &str = "/tmp/tgtdock/health";
const PERIOD: Duration = Duration::from_secs(2);

fn clock() -> Result<u64> {
    let mut t = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    ensure!(
        unsafe { libc::clock_gettime(libc::CLOCK_BOOTTIME, &mut t) } == 0,
        "No monotonic clock"
    );
    Ok(t.tv_sec as u64 * 1000 + t.tv_nsec as u64 / 1_000_000)
}

// Include process start ticks: neither a stale file nor a recycled PID proves health.
fn process(pid: u32) -> Result<String> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat"))?;
    let mut fields = stat
        .rsplit_once(") ")
        .context("Invalid process")?
        .1
        .split_whitespace();
    ensure!(
        matches!(fields.next(), Some("R" | "S" | "D" | "I")),
        "Process not running"
    );
    Ok(format!(
        "{pid}:{}",
        fields.nth(18).context("Missing start ticks")?
    ))
}

pub fn healthy() -> bool {
    let check = || -> Result<bool> {
        let status = fs::read_to_string(HEALTH)?;
        let mut fields = status.split_whitespace();
        let then = fields.next().context("Missing clock")?.parse()?;
        if clock()?.checked_sub(then).is_none_or(|age| age >= 8000) {
            return Ok(false);
        }
        for _ in 0..2 {
            let field = fields.next().context("Missing process")?;
            let (pid, _) = field.split_once(':').context("Missing pid")?;
            if process(pid.parse()?)? != field {
                return Ok(false);
            }
        }
        Ok(fields.next().is_none())
    };
    check().unwrap_or(false)
}

pub fn invalidate() {
    let _ = fs::remove_file(HEALTH);
}

fn identity(file: &File, path: &str) -> Result<()> {
    let held = file.metadata()?;
    let current = fs::symlink_metadata(path)?;
    ensure!(
        (held.dev(), held.ino()) == (current.dev(), current.ino()),
        "Engine ownership changed"
    );
    Ok(())
}

pub struct Supervisor {
    child: Child,
    admissions: File,
    portal: SocketAddrV4,
    config: File,
    control: File,
    database: File,
}

impl Supervisor {
    fn spawn(store: &Store, portal: SocketAddrV4) -> Result<(Child, File)> {
        // Sparse, private one-byte slots. A lost event or a stale poll cannot clear a session.
        let fd = unsafe { libc::memfd_create(c"td-admissions".as_ptr(), libc::MFD_CLOEXEC) };
        ensure!(fd >= 3, "Cannot allocate session evidence");
        let admissions = unsafe { File::from_raw_fd(fd) };
        admissions.set_len(1 << 31)?;
        let mut cmd = engine::command();
        // Only this child inherits the evidence file; the parent retains CLOEXEC.
        unsafe {
            cmd.pre_exec(move || {
                if libc::fcntl(fd, libc::F_SETFD, 0) == -1 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        cmd.env_remove("SETUP_CODE")
            .args([
                "-f",
                "--iscsi",
                &format!("portal={portal},nop_interval=10,nop_count=3"),
            ])
            .env("TGTDOCK_GUARD_FD", admissions.as_raw_fd().to_string())
            .env("TGTDOCK_EVENTS", "1")
            .stdin(store.events.input()?);
        ensure!(!store.stopping.load(Ordering::Acquire), "Service stopping");
        let child = cmd.spawn()?;
        engine::CHILD_PID.store(child.id(), Ordering::Release);
        Ok((child, admissions))
    }

    pub fn start(store: &Store, portal: SocketAddrV4, config: File, control: File) -> Result<Self> {
        invalidate();
        let database = File::open(format!("{}/state.sqlite", storage::CONFIG))?;
        let (child, admissions) = Self::spawn(store, portal)?;
        let mut monitor = Self {
            child,
            admissions,
            portal,
            config,
            control,
            database,
        };
        monitor.ready()?;
        Ok(monitor)
    }

    fn ready(&mut self) -> Result<()> {
        let end = Instant::now() + Duration::from_secs(10);
        loop {
            ensure!(
                self.child.try_wait()?.is_none(),
                "TGT exited; check portal and permissions"
            );
            if let Ok(live) = engine::probe(self.portal, end) {
                ensure!(live.is_empty(), "Unexpected existing targets");
                return Ok(());
            }
            ensure!(Instant::now() < end, "TGT failed to initialize");
            thread::sleep(Duration::from_millis(100));
        }
    }

    pub fn heartbeat(&mut self) -> Result<()> {
        let end = Instant::now() + Duration::from_secs(4);
        engine::probe(self.portal, end)?;
        ensure!(self.child.try_wait()?.is_none(), "TGT exited");
        let tmp = format!("{HEALTH}-{}", crate::token());
        let mut file = File::create_new(&tmp)?;
        let result = (|| -> Result<()> {
            writeln!(
                file,
                "{} {} {}",
                clock()?,
                process(std::process::id())?,
                process(self.child.id())?
            )?;
            fs::rename(&tmp, HEALTH)?;
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(tmp);
        }
        result
    }

    fn lost(&self, store: &Store) -> Result<()> {
        store.events.send("engine", 0, "-");
        self.verify(store)?;
        let tx = store.db.unchecked_transaction()?;
        tx.execute_batch("CREATE TABLE IF NOT EXISTS engine_loss(id INTEGER PRIMARY KEY CHECK(id=1), observed TEXT NOT NULL); INSERT OR REPLACE INTO engine_loss VALUES(1, strftime('%Y-%m-%dT%H:%M:%fZ','now'));")?;
        for mut d in Store::records(&tx)? {
            if d.phase != "published" {
                continue;
            }
            let mut busy = [1];
            self.admissions.read_exact_at(&mut busy, d.id as u64)?;
            if busy[0] != 0 || store.pending_redo(&d).unwrap_or(true) {
                d.save(&tx, "interrupted")?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    fn verify(&self, store: &Store) -> Result<()> {
        identity(&self.config, storage::CONFIG)?;
        identity(&self.control, "/tmp/tgtdock")?;
        identity(&self.database, &format!("{}/state.sqlite", storage::CONFIG))?;
        lifecycle::validate(&store.db)
    }

    fn replace(&mut self, app: &Shared) -> Result<()> {
        let mut guard = app
            .lock()
            .map_err(|_| anyhow::anyhow!("Lock unavailable"))?;
        ensure!(
            !guard.optimizer.running()
                && !guard.images.comparing()
                && guard.integrity.is_none()
                && guard.snapshot.is_none(),
            "Maintenance active"
        );
        guard.idle = crate::idle::Idle::default();
        guard.images = crate::images::Scan::default();
        let store = &guard.store;
        self.verify(store)?;
        let disks = store.all()?;
        ensure!(
            disks
                .iter()
                .all(|d| matches!(d.phase.as_str(), "published" | "offline" | "interrupted")),
            "Unfinished disk operation"
        );
        storage::clear_socket()?;
        (self.child, self.admissions) = Self::spawn(store, self.portal)?;
        self.ready()?;
        let mut expected = Vec::new();
        for disk in disks.iter().filter(|d| d.phase == "published") {
            if store.pieces(disk).is_err() {
                store.events.send("image", disk.id, "-");
                continue;
            }
            store.export(disk)?;
            expected.push(disk);
        }
        let live = engine::verified_targets(&disks)?;
        for disk in expected {
            ensure!(
                engine::report(&live, disk)?.is_some(),
                "Missing restored target"
            );
        }
        ensure!(!store.stopping.load(Ordering::Acquire), "Service stopping");
        self.heartbeat()?;
        store.events.send("engine_ok", 0, "-");
        Ok(())
    }

    // Keep the replacement's spawning thread alive through drain (PR_SET_PDEATHSIG).
    pub fn run(mut self, app: Shared, end: Receiver<()>) -> Result<bool> {
        let stopping = app.lock().unwrap().store.stopping.clone();
        let mut attempted = false;
        let mut failed = false;
        let mut exited = false;
        while let Err(RecvTimeoutError::Timeout) = end.recv_timeout(PERIOD) {
            if stopping.load(Ordering::Acquire) || exited {
                continue;
            }
            if self.child.try_wait()?.is_some() {
                invalidate();
                exited = true;
                let result = self.lost(&app.lock().unwrap().store);
                if attempted || result.is_err() {
                    eprintln!("TGT exited; automatic recovery blocked or exhausted");
                    continue;
                }
                attempted = true;
                if !matches!(
                    end.recv_timeout(Duration::from_secs(3)),
                    Err(RecvTimeoutError::Timeout)
                ) {
                    break;
                }
                if stopping.load(Ordering::Acquire) {
                    continue;
                }
                let old = self.child.id();
                if let Err(err) = self.replace(&app) {
                    eprintln!("Automatic TGT recovery stopped: {err}");
                    failed = true;
                }
                exited = self.child.id() == old;
            } else if failed || self.heartbeat().is_err() || stopping.load(Ordering::Acquire) {
                invalidate();
                app.lock()
                    .unwrap()
                    .store
                    .events
                    .condition("engine", 0, "-", true);
            }
        }
        invalidate();
        if self.child.try_wait()?.is_some() {
            if !exited {
                self.lost(&app.lock().unwrap().store)?;
            }
            return Ok(false);
        }
        // A transient control failure must not drop the replacement's parent thread.
        let mut warned = false;
        while engine::drain().is_err() {
            if self.child.try_wait()?.is_some() {
                self.lost(&app.lock().unwrap().store)?;
                return Ok(false);
            }
            if !warned {
                eprintln!("Shutdown waiting for verified TGT control");
                warned = true;
            }
            thread::sleep(Duration::from_millis(500));
        }
        Ok(self.child.wait()?.success() && !failed)
    }
}
