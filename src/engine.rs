use crate::Disk;
use anyhow::{Result, bail, ensure};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::Write,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

fn adm(args: &[&str], secret: Option<&str>) -> Result<String> {
    let mut child = Command::new("/usr/local/sbin/tgtadm")
        .env_remove("SETUP_CODE")
        .args(["--lld", "iscsi"])
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut pipe = child.stdin.take().unwrap();
    if let Some(value) = secret {
        let _ = pipe.write_all(value.as_bytes());
    }
    drop(pipe);
    let end = Instant::now() + Duration::from_secs(8);
    // Drain large target listings while enforcing a deadline on the CLI.
    let output = child.stdout.take().unwrap();
    let reader = thread::spawn(move || std::io::read_to_string(output));
    while child.try_wait()?.is_none() {
        if Instant::now() > end {
            let _ = child.kill();
            let _ = child.wait();
            bail!("TGT command timed out");
        }
        thread::sleep(Duration::from_millis(10));
    }
    let text = reader
        .join()
        .map_err(|_| anyhow::anyhow!("TGT reader stopped"))??;
    ensure!(child.wait()?.success(), "TGT rejected the operation");
    Ok(text)
}

pub fn show() -> Result<String> {
    let text = adm(&["-m", "target", "-o", "show"], None)?;
    ensure!(
        text.is_empty() || text.starts_with("Target ") && text.ends_with('\n'),
        "Invalid TGT response"
    );
    Ok(text)
}

pub fn verified_targets(disks: &[Disk]) -> Result<String> {
    let live = show()?;
    let mut exports = 0;
    for d in disks {
        if let Some(block) = report(&live, d)? {
            verify(block, d)?;
            exports += 1;
        }
    }
    ensure!(
        exports == live.lines().filter(|s| s.starts_with("Target ")).count(),
        "Unknown TGT export. Check targets first."
    );
    Ok(live)
}

pub fn check_portal(portal: std::net::SocketAddrV4) -> Result<()> {
    let reply = adm(&["-m", "portal", "-o", "show"], None)?;
    ensure!(
        reply.trim() == format!("Portal: {portal},1"),
        "Unexpected iSCSI listener; check ISCSI_IP and ISCSI_PORT"
    );
    Ok(())
}

fn drain_round(
    text: &str,
    mut unpublish: impl FnMut(u32) -> Result<()>,
) -> Result<BTreeMap<u32, &'static str>> {
    let mut pending = BTreeMap::new();
    let targets = text
        .strip_prefix("Target ")
        .ok_or_else(|| anyhow::anyhow!("Invalid TGT listing"))?;
    for block in targets.split("\nTarget ") {
        let (id, _) = block
            .split_once(": ")
            .ok_or_else(|| anyhow::anyhow!("Invalid target header"))?;
        let id = id.parse::<u32>()?;
        let reason = if idle(block).is_err() {
            if block.contains("        I_T nexus: ") {
                "client connected; disconnect it cleanly to continue"
            } else {
                "cannot verify session state"
            }
        } else if unpublish(id).is_err() {
            "unpublish failed; rechecking session state"
        } else {
            continue;
        };
        pending.insert(id, reason);
    }
    Ok(pending)
}

pub fn drain() -> Result<()> {
    let mut previous = BTreeMap::new();
    loop {
        let text = show()?;
        if text.is_empty() {
            break;
        }
        let pending = drain_round(&text, |id| delete_target(&id.to_string()))?;
        for (id, reason) in &pending {
            if previous.get(id) != Some(reason) {
                eprintln!("Shutdown waiting for target {id}: {reason}");
            }
        }
        previous = pending;
        thread::sleep(Duration::from_millis(500));
    }
    adm(&["-m", "system", "-o", "delete"], None)?;
    Ok(())
}

pub fn report<'a>(text: &'a str, disk: &Disk) -> Result<Option<&'a str>> {
    let prefix = format!("Target {}: ", disk.id);
    let mut start = None;
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        if line.starts_with("Target ") {
            if let Some(i) = start {
                return Ok(Some(&text[i..offset]));
            }
            if let Some(name) = line.strip_prefix(&prefix) {
                ensure!(name.trim() == disk.iqn(), "Unexpected target identity");
                start = Some(offset);
            }
        }
        offset += line.len();
    }
    Ok(start.map(|i| &text[i..]))
}

pub fn idle(block: &str) -> Result<()> {
    let (_, tail) = block
        .split_once("    I_T nexus information:\n")
        .ok_or_else(|| anyhow::anyhow!("Cannot verify sessions"))?;
    ensure!(
        tail.starts_with("    LUN information:\n"),
        "Disconnect the client first"
    );
    Ok(())
}

pub fn verify(block: &str, d: &Disk) -> Result<()> {
    if d.split.is_some() {
        let capacity = format!("LUN 1 bytes: {}", d.gib * crate::storage::GIB);
        ensure!(
            block.lines().any(|l| l.trim() == capacity),
            "Published capacity differs from saved size"
        );
    }
    for field in [
        "State: ready".to_string(),
        "LUN: 1".into(),
        format!("SCSI SN: {}", d.serial()),
        format!("Backing store path: {}", d.path().display()),
        d.ip.to_string(),
        d.client.clone(),
        d.user(),
    ] {
        ensure!(
            block.lines().any(|l| l.trim() == field),
            "Incomplete target configuration"
        );
    }
    Ok(())
}

pub fn set_setting(id: i64, name: &str, value: &str) -> Result<()> {
    if name == "rotation_rate" {
        return update_lun(id, &format!("rotation_rate={value}"));
    }
    adm(
        &[
            "-m",
            "target",
            "-o",
            "update",
            "-t",
            &id.to_string(),
            "-n",
            name,
            "-v",
            value,
        ],
        None,
    )?;
    Ok(())
}

pub fn grow(id: i64, operation: char, token: &str) -> Result<()> {
    update_lun(id, &format!("td_grow={operation}{token}"))
}

fn update_lun(id: i64, params: &str) -> Result<()> {
    adm(
        &[
            "-m",
            "logicalunit",
            "-o",
            "update",
            "-t",
            &id.to_string(),
            "-l",
            "1",
            "-P",
            params,
        ],
        None,
    )?;
    Ok(())
}

// One private, short-lived lock covers every selected LUN. The watcher must be
// a separate open description, so joining/polling never extends the worker's lock.
pub fn maintenance_gate(waiting: &[Disk]) -> Result<(File, File)> {
    let token = crate::token();
    let path = format!("/tmp/tgtdock/gate-{token}");
    let guard = File::create_new(&path)?;
    let setup = (|| -> Result<File> {
        guard.try_lock()?;
        guard.set_len(1)?;
        let watcher = File::open(&path)?;
        for (n, d) in waiting.iter().enumerate() {
            let result = adm(
                &[
                    "-m",
                    "logicalunit",
                    "-o",
                    "update",
                    "-t",
                    &d.id.to_string(),
                    "-l",
                    "1",
                    "-P",
                    &format!("td_gate={token}"),
                ],
                None,
            );
            let count = watcher.metadata()?.len();
            if count == 0 {
                break;
            }
            if let Err(error) = result {
                // A session may have arrived since the dashboard snapshot, before arming.
                if let Some(block) = report(&show()?, d)?
                    && block.contains("    I_T nexus information:\n        I_T nexus:")
                {
                    guard.set_len(0)?;
                    break;
                }
                return Err(error);
            }
            ensure!(count == n as u64 + 2, "TGT did not acknowledge maintenance");
        }
        Ok(watcher)
    })();
    fs::remove_file(&path)?;
    Ok((guard, setup?))
}

fn delete_target(tid: &str) -> Result<()> {
    // Non-forced deletion also lets TGT refuse a login racing this request.
    adm(&["-m", "target", "-o", "delete", "-t", tid], None)?;
    Ok(())
}

pub fn remove(d: &Disk) -> Result<()> {
    if let Some(block) = report(&show()?, d)? {
        idle(block)?;
        delete_target(&d.id.to_string())?;
    }
    ensure!(report(&show()?, d)?.is_none(), "Target remains active");
    // An unbound account may not exist after a restart or partial publish.
    let _ = adm(&["-m", "account", "-o", "delete", "-u", &d.user()], None);
    Ok(())
}

pub fn publish(d: &Disk, secret: &str, reclaim: bool, congestion: &str) -> Result<()> {
    let tid = d.id.to_string();
    let path = d.path();
    let user = d.user();
    let params = format!(
        "scsi_id={},scsi_sn={},thin_provisioning={},rotation_rate={}",
        d.serial(),
        d.serial(),
        u8::from(reclaim),
        d.media_type.rotation_rate()
    );
    ensure!(report(&show()?, d)?.is_none(), "Target already present");
    adm(
        &["-m", "target", "-o", "new", "-t", &tid, "-T", &d.iqn()],
        None,
    )?;
    set_setting(d.id, "read_pulse", d.read_pulse.value())?;
    if congestion != "host" {
        set_setting(d.id, "tcp_congestion", congestion)?;
    }
    adm(
        &[
            "-m",
            "logicalunit",
            "-o",
            "new",
            "-t",
            &tid,
            "-l",
            "1",
            "-b",
            path.to_str().unwrap(),
        ],
        None,
    )?;
    update_lun(d.id, &params)?;
    adm(
        &["-m", "account", "-o", "new", "-u", &user, "-p", "-"],
        Some(secret),
    )?;
    adm(
        &["-m", "account", "-o", "bind", "-t", &tid, "-u", &user],
        None,
    )?;
    adm(
        &["-m", "target", "-o", "bind", "-t", &tid, "-Q", &d.client],
        None,
    )?;
    adm(
        &[
            "-m",
            "target",
            "-o",
            "bind",
            "-t",
            &tid,
            "-I",
            &d.ip.to_string(),
        ],
        None,
    )?;
    verify(
        report(&show()?, d)?.ok_or_else(|| anyhow::anyhow!("Missing target"))?,
        d,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn drain_only_unpublishes_verified_idle_targets() {
        let idle = "    I_T nexus information:\n    LUN information:\n        LUN: 0\n";
        let busy = "    I_T nexus information:\n        I_T nexus: 5\n    LUN information:\n";
        let listing =
            format!("Target 1: a\n{busy}Target 2: b\nTarget 3: c\n{idle}Target 4: d\n{idle}");
        let mut attempted = Vec::new();
        let pending = drain_round(&listing, |id| {
            attempted.push(id);
            ensure!(id != 4, "login raced deletion");
            Ok(())
        })
        .unwrap();
        assert_eq!(attempted, [3, 4]);
        assert_eq!(pending.keys().copied().collect::<Vec<_>>(), [1, 2, 4]);
        assert_ne!(pending[&1], pending[&2]);
    }

    #[test]
    fn fail_closed_on_session_ambiguity() {
        assert!(idle("").is_err());
        assert!(
            idle("    I_T nexus information:\n        I_T nexus: 1\n    LUN information:\n")
                .is_err()
        );
        assert!(idle("    I_T nexus information:\n    LUN information:\n").is_ok());
    }
}
