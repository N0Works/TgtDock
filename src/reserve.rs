//! An explicit emergency allocation, never a source of space for ordinary growth.
use crate::{
    Store,
    storage::{self, Location, MIB},
    token,
};
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};
use std::{
    fs::{File, OpenOptions},
    os::unix::{
        fs::{FileExt, MetadataExt, OpenOptionsExt},
        io::AsRawFd,
    },
};

const HEADER: u64 = 4096;
const SIZE: u64 = 16 * MIB;

struct Reserve {
    file: File,
    phase: String,
    released: u64,
}

fn open(db: &Connection, loc: &Location) -> Result<Option<Reserve>> {
    let dir = loc.reserve_dir()?;
    let path = storage::directory(dir).join(".reserve");
    let row = db
        .query_row(
            "SELECT marker,token,device,inode,phase,released FROM reserves WHERE location=?",
            [&loc.id],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, u64>(2)?,
                    r.get::<_, u64>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, u64>(5)?,
                ))
            },
        )
        .optional()?;
    let Some((marker, token, dev, ino, phase, released)) = row else {
        ensure!(
            matches!(path.symlink_metadata(),Err(e) if e.kind()==std::io::ErrorKind::NotFound),
            "Unmanaged reserve"
        );
        return Ok(None);
    };
    ensure!(
        marker == loc.marker && token.len() == 32 && dev == dir.metadata()?.dev(),
        "Reserve storage changed"
    );
    let held = phase == "held";
    ensure!(held || phase == "released", "Interrupted reserve operation");
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    let m = file.metadata()?;
    ensure!(
        m.is_file()
            && m.dev() == dev
            && m.ino() == ino
            && m.nlink() == 1
            && m.mode() & 0o077 == 0
            && m.uid() == unsafe { libc::geteuid() }
            && m.len() == HEADER + if held { SIZE } else { 0 }
            && m.blocks() * 512 >= m.len(),
        "Reserve identity changed"
    );
    let mut header = [0; 32];
    file.read_exact_at(&mut header, 0)?;
    ensure!(header == token.as_bytes(), "Reserve identity changed");
    Ok(Some(Reserve {
        file,
        phase,
        released,
    }))
}

pub fn status(db: &Connection, loc: &Location) -> Value {
    if !loc.independent {
        return json!({"state":"unsupported"});
    }
    match open(db, loc) {
        Ok(Some(r)) => json!({"state":r.phase,"released":r.released}),
        Ok(None) => json!({"state":"none"}),
        Err(_) => json!({"state":"review"}),
    }
}

fn change(db: &Connection, loc: &Location, release: bool) -> Result<()> {
    let dir = loc.reserve_dir()?;
    let dev = dir.metadata()?.dev();
    let current = open(db, loc)?;
    if release {
        let r = current.context("No reserve")?;
        ensure!(r.phase == "held", "Reserve not held");
        // Do not truncate a file someone has repurposed, even at the same inode.
        let mut block = vec![0; 64 * 1024];
        for offset in (HEADER..HEADER + SIZE).step_by(block.len()) {
            r.file.read_exact_at(&mut block, offset)?;
            ensure!(block.iter().all(|b| *b == 0), "Reserve contents changed");
        }
        db.execute(
            "UPDATE reserves SET phase='releasing' WHERE location=?",
            [&loc.id],
        )?;
        let check = r.file.metadata()?;
        ensure!(
            check.nlink() == 1
                && check.len() == HEADER + SIZE
                && loc.reserve_dir()?.metadata()?.dev() == dev,
            "Reserve changed"
        );
        let free = storage::space(dir)?.0;
        r.file.set_len(HEADER)?;
        r.file.sync_all()?;
        let gained = storage::space(dir)?.0.saturating_sub(free);
        ensure!(
            gained > 0 && r.file.metadata()?.blocks() * 512 < SIZE,
            "No measurable space released"
        );
        db.execute(
            "UPDATE reserves SET phase='released',released=? WHERE location=?",
            params![gained, loc.id],
        )?;
    } else {
        ensure!(
            !loc.release_only
                && storage::space(dir)?.0 > 96 * MIB + if current.is_none() { HEADER } else { 0 },
            "Insufficient storage space"
        );
        let file = if let Some(r) = current {
            ensure!(r.phase == "released", "Reserve already allocated");
            db.execute(
                "UPDATE reserves SET phase='allocating' WHERE location=?",
                [&loc.id],
            )?;
            r.file
        } else {
            let key = token();
            ensure!(db.execute(
                "INSERT INTO reserves(location,marker,token,device,inode,phase)
                 SELECT ?1,?2,?3,?4,0,'allocating' WHERE NOT EXISTS (SELECT 1 FROM reserves WHERE device=?4)",
                params![loc.id,loc.marker,key,dev])? == 1, "Device already reserved");
            let file = OpenOptions::new()
                .read(true)
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(storage::directory(dir).join(".reserve"))?;
            file.write_all_at(key.as_bytes(), 0)?;
            file.set_len(HEADER)?;
            file.sync_all()?;
            dir.sync_all()?;
            db.execute(
                "UPDATE reserves SET inode=? WHERE location=?",
                params![file.metadata()?.ino(), loc.id],
            )?;
            file
        };
        let free = storage::space(dir)?.0;
        ensure!(
            free > 96 * MIB && loc.reserve_dir()?.metadata()?.dev() == dev,
            "Insufficient storage space"
        );
        if unsafe { libc::fallocate(file.as_raw_fd(), 0, HEADER as i64, SIZE as i64) } != 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        file.sync_all()?;
        let after = storage::space(dir)?.0;
        let m = file.metadata()?;
        ensure!(
            m.len() == HEADER + SIZE
                && m.blocks() * 512 >= HEADER + SIZE
                && free.saturating_sub(after) >= SIZE
                && after > 80 * MIB,
            "Reserve not backed"
        );
        db.execute(
            "UPDATE reserves SET phase='held',released=0 WHERE location=?",
            [&loc.id],
        )?;
    }
    open(db, loc)?.context("Missing reserve")?;
    Ok(())
}

impl Store {
    pub fn reserve(&mut self, id: &str, release: bool) -> Result<()> {
        let loc = self
            .locations
            .iter_mut()
            .find(|l| l.id == id)
            .context("Unknown storage")?;
        ensure!(loc.independent, "Reserve unsupported");
        change(&self.db, loc, release).context("Check recovery reserve")?;
        if release && loc.release_only {
            loc.reprobe().context("Storage offline")?;
        }
        loc.refresh();
        Ok(())
    }
}
