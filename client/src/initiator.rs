use crate::api::{Api, Disk};
use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use serde_json::json;
use std::{
    io::Write,
    net::{Ipv4Addr, SocketAddrV4, UdpSocket},
    os::windows::process::CommandExt,
    process::{Command, Stdio},
    ptr::{null, null_mut},
    thread,
    time::Duration,
};
use windows_sys::Win32::Storage::IscsiDisc::*;

#[derive(Clone, Deserialize)]
pub struct Device {
    pub number: u32,
    pub offline: bool,
    pub persistent: bool,
    pub session: String,
}

pub fn local(portal: SocketAddrV4) -> Result<(String, Ipv4Addr)> {
    let mut name = [0u16; 256];
    // The initiator API writes at most MAX_ISCSI_NAME_LEN + 1 UTF-16 units.
    ensure!(
        unsafe { GetIScsiInitiatorNodeNameW(name.as_mut_ptr()) } == 0,
        "service"
    );
    let end = name.iter().position(|&n| n == 0).context("service")?;
    let iqn = String::from_utf16(&name[..end]).context("service")?;
    ensure!(
        iqn.starts_with("iqn.") && iqn.contains(':') && iqn.len() <= 223,
        "service"
    );
    let route = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).context("address")?;
    route.connect(portal).context("address")?;
    let std::net::IpAddr::V4(ip) = route.local_addr()?.ip() else {
        bail!("address")
    };
    Ok((iqn, ip))
}

fn check_chap(value: &str) -> Result<()> {
    ensure!(
        (12..=16).contains(&value.len()) && value.bytes().all(|b| b.is_ascii_alphanumeric()),
        "chap"
    );
    Ok(())
}

fn login(disk: &Disk, portal: SocketAddrV4, secret: &str) -> Result<()> {
    disk.serial()?;
    check_chap(secret)?;
    let target = disk.target.encode_utf16().chain([0]).collect::<Vec<_>>();
    let mut endpoint = ISCSI_TARGET_PORTALW {
        Socket: portal.port(),
        ..Default::default()
    };
    for (out, ch) in endpoint
        .Address
        .iter_mut()
        .zip(portal.ip().to_string().encode_utf16())
    {
        *out = ch;
    }
    let mut user = disk.user.as_bytes().to_vec();
    let mut password = secret.as_bytes().to_vec();
    let mut options = ISCSI_LOGIN_OPTIONS {
        Version: ISCSI_LOGIN_OPTIONS_VERSION,
        // The SDK metadata exports the username/password/auth masks as C strings.
        InformationSpecified: 0x20 | 0x40 | 0x80,
        AuthType: ISCSI_CHAP_AUTH_TYPE,
        Username: user.as_mut_ptr(),
        UsernameLength: user.len() as u32,
        Password: password.as_mut_ptr(),
        PasswordLength: password.len() as u32,
        ..Default::default()
    };
    let mut session = ISCSI_UNIQUE_SESSION_ID::default();
    let mut connection = ISCSI_UNIQUE_SESSION_ID::default();
    // All buffers outlive this synchronous call. Register only after verifying the device.
    let status = unsafe {
        LoginIScsiTargetW(
            target.as_ptr(),
            false,
            null(),
            u32::MAX,
            &mut endpoint,
            0,
            null_mut(),
            &mut options,
            0,
            null(),
            false,
            &mut session,
            &mut connection,
        )
    };
    password.fill(0);
    ensure!(status == 0, "connect");
    Ok(())
}

fn windows(action: &str, portal: SocketAddrV4, disk: &Disk, session: &str) -> Result<Vec<u8>> {
    disk.serial()?;
    let request = json!({"action":action, "address":portal.ip(), "port":portal.port(), "target":disk.target,
        "client":disk.client,"size":disk.size,"session":session});
    let system = std::path::PathBuf::from(std::env::var_os("SystemRoot").context("service")?)
        .join("System32");
    let mut child = Command::new(system.join(r"WindowsPowerShell\v1.0\powershell.exe"))
        .current_dir(&system)
        .env(
            "PSModulePath",
            system.join(r"WindowsPowerShell\v1.0\Modules"),
        )
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            include_str!("target.ps1"),
        ])
        .creation_flags(0x08000000)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .context("service")?;
    writeln!(child.stdin.take().context("service")?, "{request}")?;
    let output = child.wait_with_output().context("service")?;
    match output.status.code() {
        Some(0) => Ok(output.stdout),
        Some(2) => bail!("identity"),
        Some(4) => bail!("busy"),
        _ => bail!("service"),
    }
}

pub fn inspect(portal: SocketAddrV4, disk: &Disk) -> Result<Device> {
    ensure!(local(portal)?.0 == disk.client, "identity");
    serde_json::from_slice(&windows("inspect", portal, disk, "")?).context("identity")
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Created,
    Publish,
    Discover,
    Login,
    Verify,
    Register,
}

pub fn connect(
    api: &Api,
    portal: SocketAddrV4,
    disk: &Disk,
    entered: String,
    boot: bool,
    progress: &dyn Fn(Step),
) -> Result<Device> {
    ensure!(local(portal)?.0 == disk.client, "identity");
    let secret = if entered.is_empty() {
        api.secret(disk)?
    } else {
        entered
    };
    check_chap(&secret)?;
    ensure!(
        matches!(disk.state.as_str(), "offline" | "published"),
        "identity"
    );
    api.dashboard()?.check(portal, disk, &disk.state)?;
    if disk.state == "offline" {
        progress(Step::Publish);
        api.publish(disk.id)?;
    }
    api.dashboard()?.check(portal, disk, "published")?;
    progress(Step::Discover);
    windows("discover", portal, disk, "")?;
    progress(Step::Login);
    login(disk, portal, &secret)?;
    progress(Step::Verify);
    api.remember(disk, &secret)?;
    // PnP enumeration can lag a successful login. Retry observations only.
    for _ in 0..4 {
        if let Ok(device) = inspect(portal, disk) {
            api.dashboard()?.check(portal, disk, "connected")?;
            return if boot && !device.persistent {
                progress(Step::Register);
                serde_json::from_slice(&windows("register", portal, disk, &device.session)?)
                    .context("identity")
            } else {
                Ok(device)
            };
        }
        thread::sleep(Duration::from_millis(500));
    }
    bail!("partial")
}

pub fn release(api: &Api, portal: SocketAddrV4, disk: &Disk, device: &Device) -> Result<()> {
    ensure!(device.offline, "busy");
    ensure!(local(portal)?.0 == disk.client, "identity");
    api.dashboard()?.check(portal, disk, "connected")?;
    windows("release", portal, disk, &device.session)?;
    api.dashboard()?
        .check(portal, disk, "published")
        .context("partial")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validates_before_native_call() {
        assert!(check_chap("Ab0123456789").is_ok());
        for invalid in [
            "short",
            "Ab0123456789!",
            "12345678901234567",
            "0123456789\0x",
        ] {
            assert!(check_chap(invalid).is_err());
        }
    }
}
