use crate::{
    engine,
    parts::{self, Layout},
    storage::{self, GIB, Location},
    token,
};
use anyhow::{Context, Result, bail, ensure};
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    net::Ipv4Addr,
    os::unix::fs::MetadataExt,
    path::PathBuf,
};

#[derive(Clone, Copy, Default, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ReadPulse {
    #[default]
    Inherit,
    On,
    Off,
}

impl ReadPulse {
    pub fn value(self) -> &'static str {
        match self {
            Self::Inherit if std::env::var("TGTDOCK_READ_PULSE").as_deref() == Ok("1") => "1",
            Self::On => "1",
            _ => "0",
        }
    }
}

#[derive(Clone, Copy, Default, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Congestion {
    #[default]
    Inherit,
    Bbr,
    Reno,
}

impl Congestion {
    fn name(self) -> &'static str {
        match self {
            Self::Inherit => "host",
            Self::Bbr => "bbr",
            Self::Reno => "reno",
        }
    }
}

pub struct TcpPolicy {
    allowed: Vec<Congestion>,
    default: &'static str,
}

impl TcpPolicy {
    pub fn load() -> Self {
        let allowed = fs::read_to_string("/proc/sys/net/ipv4/tcp_allowed_congestion_control")
            .unwrap_or_default();
        let requested = std::env::var("TGTDOCK_TCP_CONGESTION").unwrap_or_default();
        Self::new(&allowed, &requested)
    }

    fn new(allowed: &str, requested: &str) -> Self {
        let allowed: Vec<_> = [Congestion::Bbr, Congestion::Reno]
            .into_iter()
            .filter(|mode| allowed.split_whitespace().any(|s| s == mode.name()))
            .collect();
        let default = allowed
            .iter()
            .find(|m| m.name() == requested)
            .map_or("host", |m| m.name());
        if !requested.is_empty() && requested != default {
            eprintln!("TGTDOCK_TCP_CONGESTION unavailable; using the host default");
        }
        Self { allowed, default }
    }

    fn resolve(&self, mode: Congestion) -> &'static str {
        if self.allowed.contains(&mode) {
            mode.name()
        } else {
            self.default
        }
    }
}

#[derive(Clone, Copy, Default, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum MediaType {
    #[default]
    Hdd,
    Ssd,
}

impl MediaType {
    pub fn rotation_rate(self) -> &'static str {
        // SCSI VPD B1: 1 means non-rotating, not one revolution per minute.
        match self {
            Self::Hdd => "7200",
            Self::Ssd => "1",
        }
    }
}

#[derive(Deserialize, Serialize)]
pub struct Disk {
    #[serde(default)]
    pub media_type: MediaType,
    #[serde(default)]
    pub read_pulse: ReadPulse,
    #[serde(default)]
    tcp_congestion: Congestion,
    pub id: i64,
    pub(crate) name: String,
    pub(crate) location: String,
    pub(crate) key: String,
    pub inode: u64,
    pub gib: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub split: Option<Layout>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) grow_to: Option<u64>,
    pub client: String,
    pub ip: Ipv4Addr,
    pub(crate) phase: String,
}
impl Disk {
    pub fn iqn(&self) -> String {
        format!("iqn.2026-01.local.tgtdock:{}", self.key)
    }
    pub fn user(&self) -> String {
        format!("td{}", self.id)
    }
    pub fn serial(&self) -> &str {
        &self.key[..16]
    }
    pub fn path(&self) -> PathBuf {
        if self.split.is_some() {
            return PathBuf::from(format!("/tmp/tgtdock/{}.parts", self.key));
        }
        storage::root(&self.location)
            .expect("validated location")
            .join(".tgtdock")
            .join(format!("{}.raw", self.key))
    }
    pub(crate) fn save(&mut self, db: &Connection, phase: &str) -> Result<()> {
        self.phase = phase.into();
        self.persist(db)
    }
    fn persist(&self, db: &Connection) -> Result<()> {
        ensure!(
            db.execute(
                "UPDATE disks SET data=? WHERE id=?",
                params![serde_json::to_string(self)?, self.id]
            )? == 1,
            "Missing disk"
        );
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "lowercase", deny_unknown_fields)]
pub enum Action {
    Reserve {
        location: String,
        release: bool,
    },
    Create {
        name: String,
        location: String,
        #[serde(default)]
        locations: Vec<String>,
        part_gib: Option<u64>,
        gib: u64,
        client: String,
        ip: Ipv4Addr,
        secret: String,
        #[serde(default)]
        overcommit: bool,
    },
    #[serde(rename = "media_type")]
    MediaType {
        id: i64,
        mode: MediaType,
    },
    #[serde(rename = "read_pulse")]
    ReadPulse {
        id: i64,
        mode: ReadPulse,
    },
    #[serde(rename = "tcp_congestion")]
    TcpCongestion {
        id: i64,
        mode: Congestion,
    },
    Publish {
        id: i64,
    },
    Unpublish {
        id: i64,
    },
    Grow {
        id: i64,
        gib: u64,
        #[serde(default)]
        overcommit: bool,
    },
    Delete {
        id: i64,
        confirm: String,
    },
}

pub struct Store {
    pub events: crate::events::Events,
    pub tcp: TcpPolicy,
    pub db: Connection,
    pub locations: Vec<Location>,
    pub portal: String,
    pub stopping: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

pub(crate) fn size(request: u64, previous: u64, free: u64, overcommit: bool) -> Result<()> {
    ensure!(
        request > previous && request <= 65536,
        "Choose a larger size up to 65536 GiB"
    );
    ensure!(free > 64 << 20, "Insufficient storage space");
    ensure!(
        request * GIB <= free || overcommit,
        "Confirm thin provisioning beyond current free space"
    );
    Ok(())
}

pub(crate) fn policy(name: &str, client: &str, ip: Ipv4Addr, secret: &str) -> Result<()> {
    ensure!(
        storage::identifier(name),
        "Use 1–48 letters, numbers, underscores or hyphens"
    );
    ensure!(
        client.starts_with("iqn.")
            && (12..=223).contains(&client.len())
            && client.contains(':')
            && client
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || b".:-".contains(&c)),
        "Enter a lowercase initiator IQN"
    );
    ensure!(
        !ip.is_unspecified() && !ip.is_multicast() && !ip.is_broadcast(),
        "Invalid client address"
    );
    ensure!(
        (12..=16).contains(&secret.len()) && secret.bytes().all(|c| c.is_ascii_alphanumeric()),
        "Use 12–16 letters or digits for CHAP"
    );
    Ok(())
}

impl Store {
    pub(crate) fn all(&self) -> Result<Vec<Disk>> {
        Self::records(&self.db)
    }
    pub(crate) fn records(db: &Connection) -> Result<Vec<Disk>> {
        let mut q = db.prepare("SELECT id,data,name FROM disks ORDER BY id")?;
        let mut disks = Vec::new();
        let mut keys = std::collections::HashSet::new();
        for row in q.query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })? {
            let (id, text, name) = row?;
            let d: Disk = serde_json::from_str(&text)?;
            ensure!(
                d.id == id
                    && (1..=i64::from(i32::MAX)).contains(&id)
                    && d.name == name
                    && matches!(
                        d.phase.as_str(),
                        "creating"
                            | "growing"
                            | "growing_live"
                            | "offline"
                            | "publishing"
                            | "published"
                            | "unpublishing"
                            | "interrupted"
                            | "restoring"
                            | "deleting"
                    )
                    && (d.grow_to.is_none()
                        || matches!(d.phase.as_str(), "growing" | "growing_live"))
                    && d.key.len() == 32
                    && d.key.bytes().all(|b| b.is_ascii_hexdigit())
                    && keys.insert(d.key.clone())
                    && storage::identifier(&d.location)
                    && (1..=65536).contains(&d.gib),
                "Invalid disk record"
            );
            if let Some(layout) = &d.split {
                layout.validate(&d, &mut keys)?;
            } else {
                ensure!(d.phase != "growing_live", "Invalid disk record");
            }
            disks.push(d);
        }
        Ok(disks)
    }
    pub(crate) fn loc(&self, id: &str) -> Result<&Location> {
        let l = self
            .locations
            .iter()
            .find(|l| l.id == id)
            .context("Unknown storage")?;
        ensure!(l.free.is_some() && !l.release_only, "Storage offline");
        l.check()?;
        Ok(l)
    }
    pub(crate) fn export(&self, d: &Disk) -> Result<()> {
        ensure!(
            !self.stopping.load(std::sync::atomic::Ordering::Acquire),
            "Service stopping"
        );
        let files = self.publication_pieces(d)?;
        crate::integrity::invalidate(&self.db, d, "publish")?;
        let reclaim = files.iter().all(|p| {
            self.locations
                .iter()
                .any(|l| l.id == p.location && l.reclaim)
        });
        let secret: String =
            self.db
                .query_row("SELECT secret FROM disks WHERE id=?", [d.id], |r| r.get(0))?;
        policy(&d.name, &d.client, d.ip, &secret)?;
        if d.split.is_some() {
            parts::manifest(d.path(), d.gib, &files)?;
        }
        let result = (|| {
            if self.pending_redo(d)? {
                engine::recover(d)?;
                self.pieces(d)?;
            }
            engine::publish(
                d,
                &secret,
                reclaim,
                self.tcp.resolve(d.tcp_congestion),
                &self.stopping,
            )
        })();
        if d.split.is_some() {
            let _ = fs::remove_file(d.path());
        }
        result
    }
    fn grow_live(&self, d: &mut Disk, gib: u64, overcommit: bool) -> Result<()> {
        let live = engine::show()?;
        let block = engine::report(&live, d)?.context("Missing target")?;
        engine::verify(block, d)?;
        self.pieces(d)?;
        let layout = d.split.as_mut().context("Unpublish this disk first")?;
        let original = layout.parts.len();
        layout.plan(self, gib, d.gib, overcommit)?;
        if block.lines().any(|l| l.trim() == "Thin-provisioning: Yes") {
            for p in &layout.parts[original..] {
                ensure!(
                    self.loc(&p.location)?.reclaim,
                    "Unpublish before adding storage without reclaim"
                );
            }
        }
        d.grow_to = Some(gib);
        d.save(&self.db, "growing_live")?;
        let token = token();
        let path = PathBuf::from(format!("/tmp/tgtdock/grow-{token}"));
        let prepared = (|| -> Result<()> {
            d.split.as_mut().unwrap().allocate(self)?;
            parts::manifest(path.clone(), gib, &self.pieces(d)?)?;
            engine::grow(d.id, 'P', &token)
        })();
        let _ = fs::remove_file(path);
        if let Err(err) = prepared {
            let _ = engine::grow(d.id, 'A', &token);
            d.split.as_mut().unwrap().parts.truncate(original);
            d.grow_to = None;
            d.save(&self.db, "published")?;
            return Err(err);
        }
        // The durable layout must include every byte a client can possibly write.
        // Never roll it back on a lost commit acknowledgement.
        d.gib = gib;
        d.grow_to = None;
        if let Err(err) = d.save(&self.db, "published") {
            let _ = engine::grow(d.id, 'A', &token);
            return Err(err);
        }
        // Activation never blocks TGT's portal loop behind a boundary sync.
        for attempt in 0..=8 {
            if engine::grow(d.id, 'C', &token).is_ok() || attempt == 8 {
                break;
            }
            let live = engine::show()?;
            let block = engine::report(&live, d)?.context("Missing target")?;
            if engine::verify(block, d).is_ok() {
                return Ok(());
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        let live = engine::show()?;
        engine::verify(engine::report(&live, d)?.context("Missing target")?, d)
    }
    fn reconcile(&self, d: &mut Disk) -> Result<()> {
        ensure!(
            d.split.is_none(),
            "Interrupted split operation; review parts before recovery"
        );
        let dir = self.loc(&d.location)?.check()?;
        ensure!(d.inode != 0, "No recorded image identity");
        ensure!(
            engine::report(&engine::show()?, d)?.is_none(),
            "Target in use"
        );
        if d.phase == "growing" {
            let requested = d.grow_to.context("Unknown expansion size")?;
            ensure!(requested > d.gib && requested <= 65536, "Invalid expansion");
            // A crash before set_len leaves the original size. Never resize on replay.
            if d.path().symlink_metadata()?.len() == requested * GIB {
                d.gib = requested;
            }
        }
        storage::image(d)?.sync_all()?;
        storage::sync_dir(&dir)?;
        self.loc(&d.location)?;
        storage::image(d)?;
        d.grow_to = None;
        d.save(&self.db, "offline")
    }
    pub fn restore(&self) -> Result<()> {
        for mut d in self.all()? {
            if d.phase == "growing_live" {
                // Only the validated zero-inode suffix was never made visible to TGT.
                // Do not adopt or delete any files left by interrupted preparation.
                d.split.as_mut().unwrap().parts.retain(|p| p.inode != 0);
                d.grow_to = None;
                d.save(&self.db, "published")?;
            }
            if matches!(d.phase.as_str(), "creating" | "growing") {
                if let Err(err) = self.reconcile(&mut d) {
                    self.events.send("image", d.id, "-");
                    eprintln!("Disk {} needs review ({}): {err}", d.id, d.phase);
                }
            } else if d.phase == "published" && self.export(&d).is_err() {
                if self.pieces(&d).is_err() {
                    self.events.send("image", d.id, "-");
                } else {
                    self.events.send("engine", 0, "-");
                }
                eprintln!(
                    "Disk {} not restored; check storage and target status",
                    d.id
                );
            }
        }
        Ok(())
    }
    pub fn dashboard(&mut self) -> Result<Value> {
        for l in &mut self.locations {
            l.refresh();
        }
        for l in &self.locations {
            self.events.condition("storage", 0, &l.id, l.free.is_none());
            if l.free.is_some() {
                self.events.condition(
                    "capacity",
                    0,
                    &l.id,
                    l.pressure != storage::Pressure::Normal,
                );
                self.events.condition(
                    "critical",
                    0,
                    &l.id,
                    l.pressure == storage::Pressure::Critical,
                );
            }
        }
        let live = crate::health::healthy()
            .then(engine::show)
            .and_then(Result::ok);
        self.events.condition("engine", 0, "-", live.is_none());
        let mut rows = Vec::new();
        for d in self.all()? {
            let allocated = self
                .pieces(&d)
                .and_then(|files| {
                    files
                        .iter()
                        .try_fold(0u64, |sum, p| Ok(sum + p.file.metadata()?.blocks() * 512))
                })
                .ok();
            self.events
                .condition("image", d.id, "-", allocated.is_none());
            let split = d.split.as_ref().map(|layout| json!({"part_gib":layout.part_gib,"count":layout.parts.len(),"locations":layout.locations,
                "placement":layout.locations.iter().map(|id| layout.parts.iter().filter(|p| &p.location == id).map(|p| p.gib).sum::<u64>()).collect::<Vec<_>>() }));
            let block = live
                .as_deref()
                .map(|s| engine::report(s, &d))
                .transpose()?
                .flatten();
            let connected = block.is_some_and(|b| b.contains("        I_T nexus: "));
            let state = if live.is_none() {
                "unknown"
            } else if matches!(
                d.phase.as_str(),
                "creating" | "growing" | "growing_live" | "restoring"
            ) {
                "review"
            } else if allocated.is_none() {
                "unavailable"
            } else {
                match (d.phase.as_str(), block) {
                    ("offline", None) => "offline",
                    ("published", Some(b)) if engine::verify(b, &d).is_ok() => {
                        if connected {
                            "connected"
                        } else {
                            "published"
                        }
                    }
                    _ => "review",
                }
            };
            let integrity = crate::integrity::view(&self.db, &d)?;
            let snapshots = crate::snapshot::list(&self.db, &d)?;
            rows.push(json!({"snapshots":snapshots,"integrity":integrity,"id":d.id,"name":d.name,"location":d.location,"split":split,"size":d.gib*GIB,"allocated":allocated,"state":state,"phase":d.phase,"client":d.client,"ip":d.ip,"target":d.iqn(),"user":d.user(),"connected":connected,"link":engine::link(block,connected),"media_type":d.media_type,"read_pulse":d.read_pulse,"tcp_congestion":d.tcp_congestion}));
        }
        let mut locations = json!(self.locations);
        for (i, l) in self.locations.iter().enumerate() {
            locations[i]["reserve"] = crate::reserve::status(&self.db, l);
        }
        Ok(
            json!({"portal": self.portal, "previous_stop": crate::lifecycle::previous(&self.db)?, "ready": live.is_some(), "locations": locations, "events": self.events.snapshot(),
                "read_pulse_default": ReadPulse::Inherit.value() == "1", "disks": rows,
                "tcp_default": self.tcp.default, "tcp_allowed": self.tcp.allowed}),
        )
    }
    pub fn change(&mut self, action: Action) -> Result<()> {
        for l in &mut self.locations {
            l.refresh();
        }
        let id = match &action {
            Action::Reserve { location, release } => return self.reserve(location, *release),
            Action::Create { .. } => return self.create(action),
            Action::Publish { id }
            | Action::MediaType { id, .. }
            | Action::ReadPulse { id, .. }
            | Action::TcpCongestion { id, .. }
            | Action::Unpublish { id }
            | Action::Delete { id, .. }
            | Action::Grow { id, .. } => *id,
        };
        let mut d = self
            .all()?
            .into_iter()
            .find(|d| d.id == id)
            .context("Unknown disk")?;
        let setting = match action {
            Action::MediaType { mode, .. } => {
                let previous = d.media_type.rotation_rate();
                d.media_type = mode;
                Some(("rotation_rate", previous, mode.rotation_rate()))
            }
            Action::ReadPulse { mode, .. } => {
                let previous = d.read_pulse.value();
                d.read_pulse = mode;
                Some(("read_pulse", previous, mode.value()))
            }
            Action::TcpCongestion { mode, .. } => {
                ensure!(
                    mode == Congestion::Inherit || self.tcp.allowed.contains(&mode),
                    "TCP congestion control unavailable"
                );
                let previous = self.tcp.resolve(d.tcp_congestion);
                d.tcp_congestion = mode;
                Some(("tcp_congestion", previous, self.tcp.resolve(mode)))
            }
            _ => None,
        };
        if let Some((name, previous, value)) = setting {
            self.pieces(&d)?;
            let live = engine::show()?;
            let published = match (d.phase.as_str(), engine::report(&live, &d)?) {
                ("offline", None) => false,
                ("published", Some(block)) => {
                    engine::verify(block, &d)?;
                    true
                }
                _ => anyhow::bail!("Review incomplete disk operation"),
            };
            let tx = self.db.transaction()?;
            d.persist(&tx)?;
            if !published {
                return Ok(tx.commit()?);
            }
            // A CLI timeout may follow a successful update. Restore the old policy on either failure.
            let result = engine::set_setting(id, name, value).and_then(|()| Ok(tx.commit()?));
            if result.is_err() {
                engine::set_setting(id, name, previous)?;
            }
            return result;
        }
        if let Action::Grow {
            gib, overcommit, ..
        } = action
            && d.phase == "published"
            && d.split.is_some()
        {
            return self.grow_live(&mut d, gib, overcommit);
        }
        if matches!(action, Action::Unpublish { .. }) {
            ensure!(
                matches!(
                    d.phase.as_str(),
                    "published" | "publishing" | "unpublishing" | "interrupted"
                ),
                "Review incomplete disk operation"
            );
            if let Some(b) = engine::report(&engine::show()?, &d)? {
                engine::idle(b)?;
            }
            d.save(&self.db, "unpublishing")?;
            engine::remove(&d)?;
            return d.save(&self.db, "offline");
        }
        ensure!(
            d.phase == "offline" && engine::report(&engine::show()?, &d)?.is_none(),
            "Unpublish this disk first"
        );
        if !matches!(action, Action::Publish { .. }) {
            self.pieces(&d)?;
        }
        match action {
            Action::Publish { .. } => {
                self.publication_pieces(&d)?;
                d.save(&self.db, "publishing")?;
                self.export(&d)?;
                d.save(&self.db, "published")
            }
            Action::Grow {
                gib, overcommit, ..
            } => {
                if let Some(layout) = &mut d.split {
                    layout.plan(self, gib, d.gib, overcommit)?;
                } else {
                    size(gib, d.gib, self.loc(&d.location)?.budget()?, overcommit)?;
                }
                crate::integrity::invalidate(&self.db, &d, "growth")?;
                d.grow_to = Some(gib);
                d.save(&self.db, "growing")?;
                if let Some(layout) = &mut d.split {
                    layout.allocate(self)?;
                } else {
                    let file = storage::image(&d)?;
                    size(gib, d.gib, self.loc(&d.location)?.budget()?, overcommit)?;
                    file.set_len(gib * GIB)?;
                    file.sync_all()?;
                }
                d.gib = gib;
                d.grow_to = None;
                self.pieces(&d)?;
                d.save(&self.db, "offline")
            }
            Action::Delete { confirm, .. } => {
                ensure!(confirm == d.name, "Confirmation must match the disk name");
                ensure!(
                    crate::snapshot::list(&self.db, &d)?.is_empty(),
                    "Delete snapshots first"
                );
                d.save(&self.db, "deleting")?;
                if let Some(layout) = &d.split {
                    layout.remove(self)?;
                } else {
                    let dir = self.loc(&d.location)?.check()?;
                    storage::image(&d)?;
                    fs::remove_file(d.path())?;
                    storage::sync_dir(&dir)?;
                }
                self.db.execute("DELETE FROM disks WHERE id=?", [id])?;
                crate::integrity::forget(&self.db, &d)?;
                let root = std::path::Path::new(storage::CONFIG);
                let cleanup = |key: &str| {
                    let _ = fs::remove_file(root.join(format!("dirty-{key}")));
                    let _ = fs::remove_file(root.join(format!("blocks-v2-{key}")));
                };
                if let Some(layout) = &d.split {
                    for p in &layout.parts {
                        cleanup(&p.key);
                    }
                } else {
                    cleanup(&d.key);
                    let _ = fs::remove_file(root.join(format!("blocks-v1-{}", d.location)));
                }
                Ok(())
            }
            _ => unreachable!(),
        }
    }
    fn create(&self, action: Action) -> Result<()> {
        let Action::Create {
            name,
            location,
            locations,
            part_gib,
            gib,
            client,
            ip,
            secret,
            overcommit,
        } = action
        else {
            bail!("Expected create")
        };
        policy(&name, &client, ip, &secret)?;
        let split = if let Some(part_gib) = part_gib {
            let mut layout = Layout {
                part_gib,
                locations,
                parts: vec![],
            };
            layout.check_options(&location)?;
            layout.plan(self, gib, 0, overcommit)?;
            Some(layout)
        } else {
            ensure!(locations.is_empty(), "Invalid split disk settings");
            let l = self.loc(&location)?;
            ensure!(l.sparse, "Sparse allocation not verified");
            size(gib, 0, l.budget()?, overcommit)?;
            None
        };
        let tx = self.db.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO disks(name,data,secret) VALUES (?,'',?)",
            params![name, secret],
        )
        .context("Cannot reserve disk name")?;
        let mut d = Disk {
            media_type: MediaType::default(),
            read_pulse: ReadPulse::Inherit,
            tcp_congestion: Congestion::Inherit,
            id: tx.last_insert_rowid(),
            name,
            location,
            key: token(),
            inode: 0,
            gib,
            split,
            grow_to: None,
            client,
            ip,
            phase: String::new(),
        };
        d.save(&tx, "creating")?;
        tx.commit()?;
        if let Some(layout) = &mut d.split {
            layout.allocate(self)?;
            self.pieces(&d)?;
            return d.save(&self.db, "offline");
        }
        let location = self.loc(&d.location)?;
        let dir = location.locked_dir()?;
        size(gib, 0, location.budget()?, overcommit)?;
        let f = File::create_new(storage::directory(dir).join(format!("{}.raw", d.key)))?;
        d.inode = f.metadata()?.ino();
        d.save(&self.db, "creating")?;
        f.set_len(gib * GIB)?;
        f.sync_all()?;
        dir.sync_all()?;
        storage::image(&d)?;
        d.save(&self.db, "offline")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn legacy_disk_defaults_and_invalid_setting_modes() {
        let disk: Disk = serde_json::from_value(json!({
            "id":1,"name":"Games","location":"default","key":"a","inode":1,"gib":1,
            "client":"iqn.test","ip":"127.0.0.1","phase":"offline"
        }))
        .unwrap();
        assert!(matches!(disk.media_type, MediaType::Hdd));
        for mode in [json!(null), json!("auto"), json!("7200"), json!(1)] {
            let req = json!({"action":"media_type","id":1,"mode":mode});
            assert!(serde_json::from_value::<Action>(req).is_err());
        }
        assert!(matches!(disk.read_pulse, ReadPulse::Inherit));
        assert!(matches!(disk.tcp_congestion, Congestion::Inherit));
        for mode in [json!(true), json!(null), json!("auto"), json!(1)] {
            let req = json!({"action":"read_pulse","id":1,"mode":mode});
            assert!(serde_json::from_value::<Action>(req).is_err());
        }
    }

    #[test]
    fn congestion_uses_only_supported_algorithms_and_preserves_inheritance() {
        use Congestion::*;
        let policy = TcpPolicy::new("reno cubic bbr\n", "reno");
        assert_eq!(policy.resolve(Inherit), "reno");
        assert_eq!(policy.resolve(Bbr), "bbr");
        let moved = TcpPolicy::new("reno cubic bbr2", "bbr");
        assert_eq!(moved.resolve(Inherit), "host");
        assert_eq!(moved.resolve(Bbr), "host");
        assert_eq!(moved.resolve(Reno), "reno");
        assert_eq!(TcpPolicy::new("", "reno").resolve(Reno), "host");
        for mode in [json!(true), json!(null), json!("host"), json!("reno,bbr")] {
            let req = json!({"action":"tcp_congestion","id":1,"mode":mode});
            assert!(serde_json::from_value::<Action>(req).is_err());
        }
    }

    #[test]
    fn capacity_guards() {
        assert!(size(1, 2, GIB, true).is_err());
        assert!(size(3, 1, GIB, false).is_err());
        assert!(size(3, 1, GIB, true).is_ok());
        assert!(size(u64::MAX, 1, GIB, true).is_err());
    }
    #[test]
    fn accept_open_iscsi_initiators() {
        for iqn in [
            "iqn.1993-08.org.debian:01:abcdef",
            "iqn.2005-03.org.open-iscsi:deadbeef",
        ] {
            assert!(policy("data", iqn, Ipv4Addr::LOCALHOST, "123456789012").is_ok());
        }
    }
    #[test]
    fn reject_untrusted_parameters() {
        for bad in ["iqn.x:foo,bar", "ALL", "-I", "iqn.1991-05.example:pc\n"] {
            assert!(policy("data", bad, Ipv4Addr::LOCALHOST, "123456789012").is_err());
        }
    }
}
