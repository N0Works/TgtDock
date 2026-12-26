use serde_json::json;
use std::{
    io::Write,
    process::{Command, Stdio},
};

#[test]
fn scoped_windows_actions_with_fake_cmdlets_only() {
    let mut script = include_str!("../src/target.ps1").to_owned();
    for name in [
        "Get-Service",
        // The Get-IscsiTarget prefix also covers Get-IscsiTargetPortal.
        "New-IscsiTargetPortal",
        "Update-IscsiTargetPortal",
        "Get-IscsiTarget",
        "Get-CimInstance",
        "Get-IscsiSession",
        "Get-IscsiConnection",
        "Get-Disk",
        "Register-IscsiSession",
        "Disconnect-IscsiTarget",
    ] {
        script = script.replace(name, &format!("Test-{name}"));
    }
    let script = format!("{}\n{script}", include_str!("mock-target.ps1"));
    for (action, case, exit) in [
        ("discover", "clean", 0),
        ("discover", "new", 0),
        ("discover", "sibling", 2),
        ("register", "changed", 2),
        ("inspect", "clean", 0),
        ("register", "clean", 0),
        ("release", "sibling", 2),
        ("release", "wrong-disk", 2),
        ("release", "duplicate", 2),
        ("release", "changed", 4),
        ("release", "online", 4),
        ("release", "clean", 0),
    ] {
        let request = json!({"action":action,"case":case,"target":"iqn.2026-01.local.tgtdock:1234567890abcdef1234567890abcdef",
            "port":3269,"address":"192.0.2.1","size":1073741824,"client":"iqn.example:test",
            "session":if case=="changed" {"stale"} else {"0000000000000001-0000000000000002"}});
        let mut child = Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command", &script])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        writeln!(child.stdin.take().unwrap(), "{request}").unwrap();
        let out = child.wait_with_output().unwrap();
        assert_eq!(
            out.status.code(),
            Some(exit),
            "{action} {case}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        if exit == 0 && matches!(action, "inspect" | "register") {
            let data: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
            assert_eq!(data["number"], 42);
            assert_eq!(data["persistent"], action == "register");
        }
    }
}
