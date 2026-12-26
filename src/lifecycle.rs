//! Durable service state. Event history is deliberately lossy and cannot prove a clean stop.
use crate::{Store, storage};
use anyhow::{Result, ensure};
use rusqlite::{Connection, OptionalExtension};
use std::collections::HashSet;

pub fn validate(db: &Connection) -> Result<()> {
    let check: String = db.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
    ensure!(check == "ok", "Configuration integrity check failed");
    let version: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    let core: i64 = db.query_row(
        "SELECT count(*) FROM sqlite_schema WHERE type='table' AND name IN ('admin','locations','disks')",
        [], |r| r.get(0),
    )?;
    ensure!(
        core == 3 && matches!(version, 0 | 1),
        "Unknown configuration schema"
    );
    for (table, columns) in [
        ("admin", "id,hash"),
        ("locations", "id,marker"),
        ("disks", "id,name,data,secret"),
    ] {
        let names: String = db.query_row(
            "SELECT group_concat(name, ',') FROM pragma_table_info(?1)",
            [table],
            |r| r.get(0),
        )?;
        ensure!(names == columns, "Invalid configuration schema");
    }
    let admin: Option<String> = db
        .query_row("SELECT hash FROM admin WHERE id=1", [], |r| r.get(0))
        .optional()?;
    if let Some(hash) = &admin {
        let parsed = argon2::PasswordHash::new(hash)
            .map_err(|_| anyhow::anyhow!("Invalid password record"))?;
        ensure!(
            parsed.algorithm.as_str() == "argon2id"
                && parsed.salt.is_some()
                && parsed.hash.is_some(),
            "Invalid password record"
        );
    }
    let count: usize = db.query_row("SELECT count(*) FROM admin", [], |r| r.get(0))?;
    ensure!(
        count == usize::from(admin.is_some()),
        "Invalid administrator state"
    );
    if version == 1 {
        let (phase, enrolled): (String, i64) = db.query_row(
            "SELECT phase,enrolled,previous FROM lifecycle WHERE id=1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        ensure!(
            matches!(
                phase.as_str(),
                "first" | "legacy" | "clean" | "running" | "recovering" | "engine" | "review"
            ) && enrolled == i64::from(admin.is_some()),
            "Invalid service state"
        );
    } else {
        ensure!(admin.is_some(), "Missing administrator evidence");
    }
    let mut locations = HashSet::new();
    let mut q = db.prepare("SELECT id,marker FROM locations")?;
    for row in q.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
        let (id, marker) = row?;
        ensure!(
            storage::identifier(&id)
                && marker.len() == 32
                && marker.bytes().all(|c| c.is_ascii_hexdigit())
                && locations.insert(id),
            "Invalid storage record"
        );
    }
    let mut policy = db.prepare("SELECT secret FROM disks WHERE id=?")?;
    for d in Store::records(db)? {
        let secret: String = policy.query_row([d.id], |r| r.get(0))?;
        crate::disks::policy(&d.name, &d.client, d.ip, &secret)?;
        ensure!(
            admin.is_some()
                && locations.contains(&d.location)
                && d.split
                    .as_ref()
                    .is_none_or(|layout| layout.locations.iter().all(|id| locations.contains(id))),
            "Invalid disk ownership"
        );
    }
    Ok(())
}

pub fn init(db: &Connection, fresh: bool) -> Result<()> {
    if db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? == 0 {
        let tx = db.unchecked_transaction()?;
        tx.execute_batch("CREATE TABLE lifecycle(id INTEGER PRIMARY KEY CHECK(id=1), phase TEXT NOT NULL, previous TEXT NOT NULL, enrolled INTEGER NOT NULL); PRAGMA user_version=1;")?;
        tx.execute(
            "INSERT INTO lifecycle VALUES (1,?1,?1,?2)",
            rusqlite::params![if fresh { "first" } else { "legacy" }, !fresh],
        )?;
        tx.commit()?;
    }
    Ok(())
}

pub fn begin(db: &Connection) -> Result<()> {
    ensure!(
        db.execute(
            "UPDATE lifecycle SET previous=phase,phase='recovering' WHERE id=1",
            []
        )? == 1,
        "Missing service state"
    );
    let last = previous(db)?;
    if !matches!(last.as_str(), "clean" | "first") {
        eprintln!("Previous service state: {last}; check interrupted writes before resuming use");
    }
    Ok(())
}

pub fn previous(db: &Connection) -> Result<String> {
    Ok(
        db.query_row("SELECT previous FROM lifecycle WHERE id=1", [], |r| {
            r.get(0)
        })?,
    )
}

pub fn transition(db: &Connection, from: &str, to: &str) -> Result<()> {
    ensure!(
        db.execute(
            "UPDATE lifecycle SET phase=?2 WHERE id=1 AND phase=?1",
            [from, to]
        )? == 1,
        "Service state changed"
    );
    Ok(())
}

pub fn finish(store: &Store, clean: bool) -> Result<()> {
    let phase = if !clean {
        "engine"
    } else if store
        .all()?
        .iter()
        .any(|d| d.phase == "restoring" || store.pending_redo(d).unwrap_or(true))
    {
        "review"
    } else {
        "clean"
    };
    transition(&store.db, "running", phase)
}
