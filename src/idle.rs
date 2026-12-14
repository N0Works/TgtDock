//! One metadata check per uninterrupted idle period, not a periodic image scan.
use crate::{Disk, Store, dedup, engine, incremental::Cache, storage};
use anyhow::{Context, Result};
use std::{
    collections::HashMap,
    path::Path,
    time::{Duration, Instant},
};

pub type Selection = HashMap<i64, u64>;

pub fn revision(d: &Disk, live: &str) -> Result<Option<u64>> {
    Ok(match (d.phase.as_str(), engine::report(live, d)?) {
        ("offline", None) => Some(u64::MAX),
        ("published", Some(block)) if engine::idle(block).is_ok() => Some(
            block
                .lines()
                .find_map(|s| s.strip_prefix("    Session revision: "))
                .context("Missing session revision")?
                .parse()?,
        ),
        _ => None,
    })
}

struct Period {
    revision: u64,
    gib: u64,
    since: Instant,
    checked: bool,
}

#[derive(Default)]
pub struct Idle {
    periods: HashMap<String, Period>,
    last_poll: Option<Instant>,
    paused: bool,
}

impl Idle {
    pub fn pause(&mut self) {
        self.paused = true;
    }

    fn observe(
        &mut self,
        disks: &[Disk],
        live: &str,
        now: Instant,
        wait: Duration,
    ) -> Result<Selection> {
        let mut periods = HashMap::new();
        let mut ready = Selection::new();
        let mut due = std::collections::HashSet::new();
        for d in disks {
            let Some(rev) = revision(d, live)? else {
                continue;
            };
            let mut period = self
                .periods
                .remove(&d.key)
                .filter(|p| p.revision == rev && p.gib == d.gib)
                .unwrap_or(Period {
                    revision: rev,
                    gib: d.gib,
                    since: now,
                    checked: false,
                });
            if self.paused {
                period.checked = true;
            }
            if now.duration_since(period.since) >= wait {
                ready.insert(d.id, rev);
                if !period.checked {
                    if let Some(layout) = &d.split {
                        due.extend(layout.parts.iter().map(|p| &p.location));
                    } else {
                        due.insert(&d.location);
                    }
                    period.checked = true;
                }
            }
            periods.insert(d.key.clone(), period);
        }
        self.periods = periods;
        self.paused = false;
        for d in disks {
            if !d.split.as_ref().map_or_else(
                || due.contains(&d.location),
                |l| l.parts.iter().any(|p| due.contains(&p.location)),
            ) {
                ready.remove(&d.id);
            }
        }
        Ok(ready)
    }

    pub fn poll(&mut self, store: &Store, minutes: u32) -> Result<Selection> {
        let now = Instant::now();
        if self
            .last_poll
            .is_some_and(|last| now.duration_since(last) < Duration::from_secs(10))
        {
            return Ok(Selection::new());
        }
        self.last_poll = Some(now);
        let disks = store.all()?;
        let live = engine::verified_targets(&disks)?;
        let ready = self.observe(
            &disks,
            &live,
            Instant::now(),
            Duration::from_secs(u64::from(minutes) * 60),
        )?;
        if ready.is_empty() {
            return Ok(ready);
        }
        let mut selected = Selection::new();
        let mut groups = HashMap::<_, Vec<_>>::new();
        for d in disks.iter().filter(|d| ready.contains_key(&d.id)) {
            let Ok(pieces) = store.pieces(d) else {
                continue;
            };
            for p in pieces {
                if dedup::btrfs(&p.file)? {
                    groups
                        .entry(p.location)
                        .or_default()
                        .push(((d.id, p.key.to_owned()), p.file));
                }
            }
        }
        for (location, group) in groups {
            let (keys, files): (Vec<_>, Vec<_>) = group.into_iter().unzip();
            let owners = keys.iter().map(|(id, _)| *id).collect::<Vec<_>>();
            if Cache::new(Path::new(storage::CONFIG), location, keys).needs_work(&files)? {
                selected.extend(owners.into_iter().map(|id| (id, ready[&id])));
            }
        }
        Ok(selected)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idle_periods_are_per_disk_and_short_sessions_reset_them() -> Result<()> {
        let disks: Vec<Disk> = (1..=2)
            .map(|id| {
                serde_json::from_value(serde_json::json!({
            "id":id,"name":"a","location":"default","key":format!("{id:032x}"),"inode":id,
            "gib":1,"client":"pc","ip":"127.0.0.1","phase":if id == 1 {"published"} else {"offline"}
        })).unwrap()
            })
            .collect();
        let mut idle = Idle::default();
        let now = Instant::now();
        let sample = |idle: &mut Idle, sec, revision, active| {
            let nexus = if active { "        I_T nexus: 1\n" } else { "" };
            let live = format!(
                "Target 1: {}\n    Session revision: {revision}\n    I_T nexus information:\n{nexus}    LUN information:\n",
                disks[0].iqn()
            );
            idle.observe(
                &disks,
                &live,
                now + Duration::from_secs(sec),
                Duration::from_secs(600),
            )
        };
        assert!(sample(&mut idle, 0, 0, false)?.is_empty());
        assert!(sample(&mut idle, 590, 1, false)?.is_empty());
        assert_eq!(
            sample(&mut idle, 600, 1, false)?,
            Selection::from([(2, u64::MAX)])
        );
        assert!(sample(&mut idle, 1189, 1, false)?.is_empty());
        assert_eq!(sample(&mut idle, 1190, 1, false)?.len(), 2);
        assert!(sample(&mut idle, 2300, 1, false)?.is_empty());
        assert!(sample(&mut idle, 2400, 2, true)?.is_empty());
        assert!(sample(&mut idle, 3000, 2, false)?.is_empty());
        idle.pause();
        assert!(sample(&mut idle, 3600, 2, false)?.is_empty());
        assert!(sample(&mut idle, 4200, 2, false)?.is_empty());
        assert!(sample(&mut idle, 4300, 3, false)?.is_empty());
        assert_eq!(sample(&mut idle, 4900, 3, false)?.len(), 2);
        Ok(())
    }
}
