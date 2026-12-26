//! Ordered sparse extents. The durable layout lives in the disk's SQLite record.
use crate::{
    Disk, Store,
    storage::{self, GIB},
    token,
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    fs::{self, File, OpenOptions},
    io::Write,
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::PathBuf,
};

const MAX_PARTS: usize = 4096;

#[derive(Deserialize, Serialize)]
pub struct Layout {
    pub part_gib: u64,
    pub locations: Vec<String>,
    pub parts: Vec<Part>,
}

#[derive(Deserialize, Serialize)]
pub struct Part {
    pub location: String,
    pub key: String,
    pub inode: u64,
    pub gib: u64,
}

pub struct Piece<'a> {
    pub location: &'a str,
    pub key: &'a str,
    pub file: File,
}

impl Part {
    fn path(&self) -> Result<PathBuf> {
        Ok(storage::root(&self.location)?
            .join(".tgtdock")
            .join(format!("{}.part", self.key)))
    }
    fn open(&self, dev: u64) -> Result<File> {
        let f = OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(self.path()?)
            .context("Cannot open disk part")?;
        let m = f.metadata()?;
        ensure!(
            m.is_file()
                && m.nlink() == 1
                && m.uid() == unsafe { libc::geteuid() }
                && m.dev() == dev
                && m.ino() == self.inode
                && m.len() == self.gib * GIB,
            "Disk part identity or size changed"
        );
        Ok(f)
    }
}

impl Layout {
    pub fn check_options(&self, first: &str) -> Result<()> {
        ensure!(
            matches!(self.part_gib, 1 | 4 | 16 | 64)
                && self.locations.first().is_some_and(|s| s == first)
                && self.locations.iter().all(|s| storage::identifier(s))
                && self.locations.iter().collect::<HashSet<_>>().len() == self.locations.len(),
            "Invalid split disk settings"
        );
        Ok(())
    }
    pub fn validate(&self, d: &Disk, keys: &mut HashSet<String>) -> Result<()> {
        self.check_options(&d.location)?;
        let pending = matches!(d.phase.as_str(), "creating" | "growing");
        let live = d.phase == "growing_live";
        ensure!(
            d.inode == 0 && !self.parts.is_empty() && self.parts.len() <= MAX_PARTS,
            "Invalid split disk record"
        );
        let mut total = 0;
        for p in &self.parts {
            ensure!(
                self.locations.contains(&p.location)
                    && p.key.len() == 32
                    && p.key.bytes().all(|b| b.is_ascii_hexdigit())
                    && keys.insert(p.key.clone())
                    && (1..=self.part_gib).contains(&p.gib)
                    && (p.inode != 0 || pending || live),
                "Invalid split disk record"
            );
            if live {
                // A recovery record must separate the original prefix from the
                // uncommitted suffix exactly at the old capacity, never mid-part.
                ensure!(
                    if total < d.gib {
                        p.inode != 0 && p.gib <= d.gib - total
                    } else {
                        p.inode == 0
                    },
                    "Invalid split disk record"
                );
            }
            total += p.gib;
        }
        ensure!(
            total == d.grow_to.unwrap_or(d.gib)
                && total <= 65536
                && (d.grow_to.is_none() && !live
                    || (d.phase == "growing" || live) && total > d.gib),
            "Invalid split disk record"
        );
        Ok(())
    }

    // Minimize projected utilization relative to available bytes. Keep all existing
    // offsets fixed, including a short last part from an earlier expansion.
    fn append(&mut self, free: &[u64], mut gib: u64, overcommit: bool) -> Result<()> {
        ensure!(
            self.parts.len() as u64 + gib.div_ceil(self.part_gib) <= MAX_PARTS as u64,
            "Choose a larger part size (maximum 4096 parts)"
        );
        let mut assigned = vec![0u64; free.len()];
        while gib > 0 {
            let length = gib.min(self.part_gib);
            let i = (0..free.len())
                .filter(|&i| overcommit || (assigned[i] + length) * GIB <= free[i])
                .min_by_key(|&i| (u128::from(assigned[i] + length) << 64) / u128::from(free[i]))
                .context("Parts do not fit the selected locations")?;
            self.parts.push(Part {
                location: self.locations[i].clone(),
                key: token(),
                inode: 0,
                gib: length,
            });
            assigned[i] += length;
            gib -= length;
        }
        Ok(())
    }
    pub fn plan(&mut self, store: &Store, gib: u64, previous: u64, overcommit: bool) -> Result<()> {
        let mut free = Vec::new();
        let mut devices = HashSet::new();
        let mut independent = true;
        for id in &self.locations {
            let loc = store.loc(id)?;
            ensure!(loc.sparse, "Sparse allocation not verified");
            ensure!(
                devices.insert(loc.locked_dir()?.metadata()?.dev()),
                "Choose distinct storage devices"
            );
            independent &= loc.independent;
            free.push(loc.budget()?);
        }
        let total = if independent {
            free.iter().copied().fold(0u64, u64::saturating_add)
        } else {
            *free.iter().min().context("Storage offline")?
        };
        super::disks::size(gib, previous, total, overcommit)?;
        self.append(&free, gib - previous, overcommit)
    }
    pub fn allocate(&mut self, store: &Store) -> Result<()> {
        let mut dirs = HashMap::new();
        for p in self.parts.iter_mut().filter(|p| p.inode == 0) {
            if !dirs.contains_key(&p.location) {
                dirs.insert(p.location.clone(), store.loc(&p.location)?.locked_dir()?);
            }
            let dir = dirs[&p.location];
            store.loc(&p.location)?.budget()?;
            let path = storage::directory(dir).join(format!("{}.part", p.key));
            let f = File::create_new(path)?;
            p.inode = f.metadata()?.ino();
            f.set_len(p.gib * GIB)?;
            f.sync_all()?;
        }
        for dir in dirs.values() {
            dir.sync_all()?;
        }
        Ok(())
    }
    pub fn remove(&self, store: &Store) -> Result<()> {
        for p in &self.parts {
            let dir = store.loc(&p.location)?.locked_dir()?;
            let _checked = p.open(dir.metadata()?.dev())?;
            fs::remove_file(storage::directory(dir).join(format!("{}.part", p.key)))?;
            dir.sync_all()?;
        }
        Ok(())
    }
}

impl Store {
    pub fn pending_redo(&self, d: &Disk) -> Result<bool> {
        let Some(layout) = &d.split else {
            return Ok(false);
        };
        let first = layout.parts.first().context("Invalid split disk record")?;
        let dir = self.loc(&first.location)?.locked_dir()?;
        let path = storage::directory(dir).join(format!(".redo-{}", d.key));
        match path.symlink_metadata() {
            Ok(_) => Ok(true),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(e.into()),
        }
    }
    pub fn pieces<'a>(&self, d: &'a Disk) -> Result<Vec<Piece<'a>>> {
        ensure!(!self.pending_redo(d)?, "Split recovery required");
        self.publication_pieces(d)
    }
    pub(crate) fn publication_pieces<'a>(&self, d: &'a Disk) -> Result<Vec<Piece<'a>>> {
        let Some(layout) = &d.split else {
            let dev = self.loc(&d.location)?.locked_dir()?.metadata()?.dev();
            let file = storage::image(d)?;
            ensure!(file.metadata()?.dev() == dev, "Storage changed");
            return Ok(vec![Piece {
                location: &d.location,
                key: &d.key,
                file,
            }]);
        };
        let mut devices = HashMap::new();
        for part in &layout.parts {
            if !devices.contains_key(&part.location) {
                devices.insert(
                    &part.location,
                    self.loc(&part.location)?.locked_dir()?.metadata()?.dev(),
                );
            }
        }
        layout
            .parts
            .iter()
            .map(|p| {
                Ok(Piece {
                    location: &p.location,
                    key: &p.key,
                    file: p.open(devices[&p.location])?,
                })
            })
            .collect()
    }
}

// One private handoff per publication or growth. It is not a recovery source.
pub fn manifest(path: PathBuf, gib: u64, files: &[Piece<'_>]) -> Result<()> {
    let tmp = path.with_extension(token());
    let mut out = File::create_new(&tmp)?;
    let result = (|| -> Result<()> {
        writeln!(out, "TDS1 {} {}", files.len(), gib * GIB)?;
        for p in files {
            let m = p.file.metadata()?;
            writeln!(
                out,
                "{} {} {} {} {}",
                p.location,
                p.key,
                m.dev(),
                m.ino(),
                m.len()
            )?;
        }
        fs::rename(&tmp, path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn online_intent_requires_an_exact_pinned_prefix() -> Result<()> {
        let mut d: Disk = serde_json::from_value(serde_json::json!({
            "id": 1, "key": "a".repeat(32), "name": "test", "ip": "127.0.0.1",
            "location": "default", "client": "iqn.example:test", "inode": 0,
            "gib": 4, "grow_to": 5, "phase": "growing_live"
        }))?;
        let mut layout = Layout {
            part_gib: 4,
            locations: vec![d.location.clone()],
            parts: vec![],
        };
        layout.append(&[8 * GIB], 5, false)?;
        let valid = |l: &Layout, d: &Disk| l.validate(d, &mut HashSet::new()).is_ok();
        assert!(!valid(&layout, &d));
        layout.parts[0].inode = 10;
        assert!(valid(&layout, &d));
        d.gib = 3;
        assert!(!valid(&layout, &d));
        d.gib = 4;
        layout.parts[1].inode = 11;
        assert!(!valid(&layout, &d));
        Ok(())
    }

    #[test]
    fn weighted_allocation_and_append_only_growth() -> Result<()> {
        let mut layout = Layout {
            part_gib: 4,
            locations: vec!["a".into(), "b".into()],
            parts: vec![],
        };
        layout.append(&[8 * GIB, 16 * GIB], 21, false)?;
        assert_eq!(layout.parts.len(), 6);
        assert_eq!(
            layout
                .parts
                .iter()
                .filter(|p| p.location == "a")
                .map(|p| p.gib)
                .sum::<u64>(),
            8
        );
        let last = layout.parts[5].key.clone();
        layout.append(&[8 * GIB, 16 * GIB], 4, false)?;
        assert_eq!(layout.parts[5].key, last);
        assert_eq!(layout.parts[5].gib, 1);
        assert!(layout.append(&[3 * GIB, 3 * GIB], 4, false).is_err());
        assert!(layout.append(&[GIB, GIB], 65536, true).is_err());
        Ok(())
    }
}
