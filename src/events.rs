//! Lossy notifications only. The event receiver never takes the management lock.
use crate::{Disk, storage};
use anyhow::{Result, ensure};
use rusqlite::{Connection, OpenFlags, params};
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    io::ErrorKind,
    os::{fd::OwnedFd, unix::net::UnixDatagram},
    path::Path,
    process::Stdio,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant, SystemTime},
};

#[derive(Clone, Debug, Eq, Hash, PartialEq, Serialize)]
struct Event {
    kind: String,
    disk: i64,
    location: String,
    reason: String,
}

impl Event {
    fn valid(&self) -> bool {
        let local = self.location.is_empty();
        let disk = self.disk > 0;
        if self.disk < 0 || (!local && !storage::identifier(&self.location)) {
            return false;
        }
        match self.kind.as_str() {
            "read" | "write" | "flush" | "reclaim" => {
                disk && !local
                    && matches!(
                        self.reason.as_str(),
                        "short" | "space" | "readonly" | "denied" | "io"
                    )
            }
            _ if self.reason != "-" => false,
            "lost" | "logout" | "reconnected" | "image" | "image_ok" | "snapshot" => disk && local,
            "capacity" | "capacity_ok" | "critical" | "critical_ok" | "storage" | "storage_ok" => {
                !disk && !local
            }
            "engine" | "engine_ok" | "shutdown" | "started" => !disk && local,
            _ => false,
        }
    }

    fn parse(bytes: &[u8], state: &Connection) -> Result<Self> {
        let mut fields = std::str::from_utf8(bytes)?.split(' ');
        let (Some(kind), Some(id), Some(key), Some(reason), None) = (
            fields.next(),
            fields.next(),
            fields.next(),
            fields.next(),
            fields.next(),
        ) else {
            anyhow::bail!("invalid event")
        };
        let disk = id.parse::<i64>()?;
        let location = if matches!(kind, "read" | "write" | "flush" | "reclaim") {
            ensure!(
                key.len() == 32 && key.bytes().all(|b| b.is_ascii_hexdigit()),
                "invalid key"
            );
            let data: String =
                state.query_row("SELECT data FROM disks WHERE id=?", [disk], |r| r.get(0))?;
            let d: Disk = serde_json::from_str(&data)?;
            ensure!(d.id == disk, "disk mismatch");
            if let Some(layout) = d.split {
                let mut matches = layout.parts.into_iter().filter(|p| p.key == key);
                let Some(part) = matches.next() else {
                    anyhow::bail!("unknown part")
                };
                ensure!(matches.next().is_none(), "ambiguous part");
                part.location
            } else {
                ensure!(d.key == key, "unknown image");
                d.location
            }
        } else if matches!(
            kind,
            "capacity" | "capacity_ok" | "critical" | "critical_ok" | "storage" | "storage_ok"
        ) {
            key.to_owned()
        } else {
            ensure!(key == "-", "unexpected location");
            String::new()
        };
        let event = Self {
            kind: kind.into(),
            disk,
            location,
            reason: reason.into(),
        };
        ensure!(event.valid(), "invalid event");
        Ok(event)
    }
}

#[derive(Serialize)]
struct Record {
    #[serde(flatten)]
    event: Event,
    count: i64,
    last: String,
}

fn history(home: &Path) -> Result<Connection> {
    let db = Connection::open_with_flags(
        home.join("events.sqlite"),
        OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_CREATE
            | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )?;
    db.busy_timeout(Duration::ZERO)?;
    db.execute_batch("PRAGMA synchronous=FULL; PRAGMA journal_mode=DELETE; PRAGMA max_page_count=256;
        CREATE TABLE IF NOT EXISTS events(kind TEXT, disk INTEGER, location TEXT, reason TEXT, count INTEGER, last TEXT, UNIQUE(kind,disk,location,reason));")?;
    Ok(db)
}

fn recent(db: &Connection) -> Result<Vec<Record>> {
    let mut q = db.prepare(
        "SELECT kind,disk,location,reason,count,last FROM events ORDER BY rowid DESC LIMIT 128",
    )?;
    let rows = q
        .query_map([], |r| {
            Ok(Record {
                event: Event {
                    kind: r.get(0)?,
                    disk: r.get(1)?,
                    location: r.get(2)?,
                    reason: r.get(3)?,
                },
                count: r.get(4)?,
                last: r.get(5)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for row in &rows {
        ensure!(
            row.event.valid()
                && row.count > 0
                && chrono::DateTime::parse_from_rfc3339(&row.last).is_ok(),
            "invalid history"
        );
    }
    Ok(rows)
}

fn record(db: &mut Connection, event: &Event, count: i64, last: &str) -> Result<()> {
    let tx = db.transaction()?;
    tx.execute("INSERT OR REPLACE INTO events VALUES (?1,?2,?3,?4,?5 + COALESCE((SELECT count FROM events WHERE kind=?1 AND disk=?2 AND location=?3 AND reason=?4),0),?6)",
        params![event.kind,event.disk,event.location,event.reason,count,last])?;
    tx.execute("DELETE FROM events WHERE rowid IN (SELECT rowid FROM events ORDER BY rowid DESC LIMIT -1 OFFSET 128)", [])?;
    tx.commit()?;
    Ok(())
}

#[derive(Default)]
struct View {
    records: Mutex<Vec<Record>>,
    degraded: AtomicBool,
    stop: AtomicBool,
}

impl View {
    fn warn(&self) {
        if !self.degraded.swap(true, Ordering::Relaxed) {
            eprintln!("Event collection degraded: some records may be missing");
        }
    }
    fn refresh(&self, db: &Connection) -> Result<()> {
        let rows = recent(db)?;
        *self.records.lock().unwrap() = rows;
        Ok(())
    }
    fn receive(&self, rx: UnixDatagram) -> Result<()> {
        let home = Path::new(storage::CONFIG);
        let state = Connection::open_with_flags(
            home.join("state.sqlite"),
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )?;
        state.busy_timeout(Duration::from_millis(200))?;
        let mut db = history(home).ok();
        if db.as_ref().is_none_or(|db| self.refresh(db).is_err()) {
            self.warn();
        }
        let mut logs = Vec::new();
        let mut window = Instant::now();
        let mut buffer = [0; 112];
        loop {
            let draining = self.stop.load(Ordering::Acquire);
            let mut batch: Vec<(Event, i64, String)> = Vec::new();
            for _ in 0..64 {
                match rx.recv(&mut buffer) {
                    Ok(n) => {
                        let Ok(event) = Event::parse(&buffer[..n], &state) else {
                            self.warn();
                            continue;
                        };
                        let last = chrono::DateTime::<chrono::Utc>::from(SystemTime::now())
                            .to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
                        if let Some((prev, count, time)) = batch.last_mut()
                            && *prev == event
                        {
                            *count += 1;
                            *time = last;
                        } else {
                            batch.push((event, 1, last));
                        }
                    }
                    Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                        break;
                    }
                    Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                    Err(e) => return Err(e.into()),
                }
            }
            if batch.is_empty() {
                if draining {
                    break;
                }
                continue;
            }
            if window.elapsed() >= Duration::from_secs(60) {
                logs.clear();
                window = Instant::now();
            }
            if db.is_none() {
                db = history(home).ok();
            }
            for (event, count, last) in batch {
                if logs.len() < 32 && !logs.contains(&event) {
                    eprintln!(
                        "{last} event={} disk={} storage={} reason={}",
                        event.kind, event.disk, event.location, event.reason
                    );
                    logs.push(event.clone());
                }
                if db
                    .as_mut()
                    .is_none_or(|db| record(db, &event, count, &last).is_err())
                {
                    self.warn();
                }
            }
            if let Some(db) = &db
                && self.refresh(db).is_err()
            {
                self.warn();
            }
        }
        Ok(())
    }
}

pub struct Events {
    tx: UnixDatagram,
    view: Arc<View>,
    active: HashSet<(&'static str, i64, String)>,
}

pub struct Receiver(Arc<View>, Option<thread::JoinHandle<()>>);
impl Drop for Receiver {
    fn drop(&mut self) {
        self.0.stop.store(true, Ordering::Release);
        if self.1.take().unwrap().join().is_err() {
            self.0.warn();
        }
    }
}

impl Events {
    pub fn start() -> Result<(Self, Receiver)> {
        let (tx, rx) = UnixDatagram::pair()?;
        tx.set_nonblocking(true)?;
        rx.set_read_timeout(Some(Duration::from_millis(25)))?;
        let view = Arc::new(View::default());
        let reader = view.clone();
        let handle = thread::Builder::new().spawn(move || {
            if reader.receive(rx).is_err() {
                reader.warn();
            }
        })?;
        Ok((
            Self {
                tx,
                view: view.clone(),
                active: HashSet::new(),
            },
            Receiver(view, Some(handle)),
        ))
    }
    pub fn input(&self) -> Result<Stdio> {
        Ok(OwnedFd::from(self.tx.try_clone()?).into())
    }
    pub fn send(&self, kind: &str, id: i64, location: &str) {
        if self
            .tx
            .send(format!("{kind} {id} {location} -").as_bytes())
            .is_err()
        {
            self.view.warn();
        }
    }
    pub fn condition(&mut self, kind: &'static str, id: i64, location: &str, failed: bool) {
        let key = (kind, id, location.to_owned());
        if failed {
            if self.active.insert(key) {
                self.send(kind, id, location);
            }
        } else if self.active.remove(&key) {
            self.send(&format!("{kind}_ok"), id, location);
        }
    }
    pub fn snapshot(&self) -> Value {
        json!({"degraded":self.view.degraded.load(Ordering::Relaxed),"records":*self.view.records.lock().unwrap()})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_restart_safe_history() -> Result<()> {
        let home = tempfile::tempdir()?;
        let mut db = history(home.path())?;
        let mut e = Event::parse(b"lost 1 - -", &db)?;
        for disk in 1..=130 {
            e.disk = disk;
            record(&mut db, &e, 1, "2026-01-01T00:00:00Z")?;
        }
        e.disk = 3;
        record(&mut db, &e, 2, "2026-01-01T00:00:01Z")?;
        drop(db);
        let rows = recent(&history(home.path())?)?;
        assert_eq!(rows.len(), 128);
        assert_eq!(rows[0].event, e);
        assert_eq!(rows[0].count, 3);
        assert_eq!(rows[0].last, "2026-01-01T00:00:01Z");
        assert!(rows.iter().all(|r| r.event.disk > 2));
        Ok(())
    }

    #[test]
    fn reject_unknown_or_untrusted_events() -> Result<()> {
        let db = Connection::open_in_memory()?;
        for msg in [
            "read 1 secret io",
            "lost -1 - -",
            "logout 0 - -",
            "storage 0 ../x -",
            "image 1 - secret",
            "started 0 - - extra",
        ] {
            assert!(Event::parse(msg.as_bytes(), &db).is_err());
        }
        Ok(())
    }
}
