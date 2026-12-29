# TgtDock Client — Windows preview

Optional Windows x64 client, available as a portable executable and per-user installer. Build from this directory with Rust 1.100.0 (pinned here), MSVC and the Windows SDK. The server still builds separately on Linux. Use the matching TgtDock revision; older versions do not recognize `desktoplogin`.

```powershell
cargo test --release --locked
cargo clippy --release --all-targets --locked -- -D warnings
cargo build --release --locked
.\target\release\tgtdock-client.exe
```

The executable contains the GPUI interface and the fixed Windows PowerShell helper. No tray service or TgtDock driver is needed. Requires Windows PowerShell 5.1 with the inbox iSCSI and Storage modules and a working GPU backend. The tests use a loopback HTTPS fixture, a mock keyring and fake cmdlets, not a live SAN. Do not test against active disks. Live verification is [pending](../docs/tasks/windows-client.md).

1. Finish setup on the web. Both builds request administrator privileges at launch. Select an address under **Local network** or enter the management IPv4 address and HTTPS port manually. **Search again** repeats the search. Advertisements use mDNS (UDP 5353). A **Saved portal** is only a hint from Windows and assumes the same management IP and port 8326. Correct these if needed. Use the administrator password and the `WebUI certificate SHA-256` value from trusted container logs. Compare all 64 hexadecimal digits. The verified pin is remembered for this endpoint. Investigate any change before entering a replacement. Never obtain the pin from an untrusted download. The administrator password is not saved. Sign out to revoke just this app session.
2. For connection operations check the Microsoft iSCSI service with `iscsicpl` and run the trusted executable as administrator. The app does not enable services or change Windows startup policy. A storage network must be isolated: CHAP does not encrypt disk traffic.
3. Choose an authorized disk, or choose **New disk** to create and publish a single RAW disk. Confirm the detected route address; behind NAT use the source IPv4 seen by TGT. On first login to an existing target supply its disk-specific CHAP password, not the administrator password. New credentials are generated automatically. They are stored in Windows Credential Manager under the server and certificate, not alongside the portable executable. Keep an independent secure backup before changing certificate, management address, PC or Windows profile. If creation is interrupted, check the web dashboard before retrying; a pending credential can remain under the disk name.
4. Boot reconnection is opt-in for the verified session. It requires the Microsoft initiator to start at boot. Closing the app or signing out does not release storage. Registering a session alone does not prove boot recovery. Manage persistent entries in `iscsicpl`.
5. **Check Windows disk** verifies one matching portal, session, LUN 1, serial and size. A server session is not a mounted volume. Use `diskmgmt.msc` to inspect the identified device. Never initialize an existing disk. Before disconnecting, close all users and take only the intended disk offline in Windows. The app refuses online disks, never forces logout and does not remove persistent entries or unpublish the target. If a check fails, refresh both sides before making another change.

6. Choose **Expand disk**, enter the final total in GiB and review the old and new sizes before confirming. This operation cannot shrink the disk. RAW needs a disconnected, unpublished target. Split disks also support experimental growth while waiting or connected. For connected expansion, check the Windows disk first. Review the resulting size in Disk Management and rescan if needed. The client never formats, initializes, changes online state, or resizes partitions or filesystems.

## Windows packaging and local image builds

The app remembers your language separately from the installer. With no app preference, it uses the current user's setup language when present and defaults to Korean otherwise.

From `client/` on Windows x64 with PowerShell 7, Python 3 and NSIS 3 installed, run `pwsh -NoProfile -File ./package.ps1`. It builds the locked release and creates `TgtDock-Client-Portable-x64.exe`, `TgtDock-Client-Setup-x64.exe`, `TgtDock-Client-Notices.txt` and `TgtDock-Client-SHA256SUMS.txt` in the repository's `dist/`. The installer uses `%LOCALAPPDATA%\\Programs\\TgtDock Client` and a Start menu shortcut. Choose English or Korean at startup and optionally create a desktop shortcut on the finish page. Uninstalling uses the selected language and leaves credentials, sessions and storage untouched.

Build the Docker image from the repository root with those four files present to offer them on the login page. The release workflow uses one Windows build for both Docker jobs. A checkout with none of the files builds a server without links. Partial bundles and mismatched checksums fail the build. No Linux desktop binaries are produced.

Verify the server fingerprint against trusted logs before downloading. `Get-FileHash -Algorithm SHA256 .\\TgtDock-Client-Setup-x64.exe` should agree with the corresponding checksum. Checksums detect corruption, not publisher identity. These preview builds are not Authenticode-signed.
