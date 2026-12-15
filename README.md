# TgtDock

**English** · [한국어](README.ko.md)

**Connect Unraid storage to your PC as an iSCSI disk.** Unlike a shared folder, it appears as a disk in Windows Disk Management. The data lives in files on Unraid.

[Install](#install-on-unraid) · [First disk](#create-your-first-disk) · [Windows](#connect-from-windows) · [Linux](#connect-from-linux) · [Help](#troubleshooting)

> [!WARNING]
> **Preview: use disposable test data only.** Connect one PC per disk.
> Keep iSCSI on a trusted private network. CHAP authenticates the client but does not encrypt disk traffic.

![TgtDock dashboard showing connection status, authorized PCs, allocated space and free storage](docs/images/dashboard.png)

In this example, **Build cache** appears as a **128 GiB** disk on the PC but uses **26 GiB** on Unraid. Thin provisioning does not reserve the rest. Watch free space on the server, too.

<details>
<summary>What has been tested?</summary>

- **Windows:** One [Unraid trial on a direct pool](docs/validation.md#unraid-and-windows-observations) verified space reclaim and manual reconnection after a container restart. Automatic reconnection after a PC reboot remains unverified.
- **Linux:** A [Debian 13 VM](docs/validation.md#debian-kernel-initiator-test) tested loopback login, ext4 I/O, `fstrim`, expansion and automatic login after reboot. Ubuntu, a separate Linux PC over a LAN and automatic mounting remain unverified. [Reproduce the test on Windows](docs/validation.md#reproduce-on-windows).
- **Experimental:** Split storage, online expansion and Btrfs block deduplication have [isolated local tests](docs/validation.md), not production storage validation.

</details>

## Install on Unraid

Already installed? [Create your first disk](#create-your-first-disk). There is no Community Apps listing yet.

### 1. Choose an image

Check [Docker Hub tags](https://hub.docker.com/r/ahhgo326/tgtdock/tags) for a published `linux/amd64` version. In step 2, set **Repository** to `ahhgo326/tgtdock:VERSION`, replacing `VERSION` with the exact version number. Skip tags ending in `-source`: they contain source files, not the server. There is no `latest` tag.

**No runtime tag yet?** Keep `tgtdock:local` in the template. Download the source and run this on Unraid from the folder containing `Dockerfile` with BuildKit enabled.

```sh
docker build -t tgtdock:local .
```

<details>
<summary>Build on another computer for x86-64 Unraid</summary>

On the build machine:

```sh
docker build --platform linux/amd64 -t tgtdock:local .
docker save -o tgtdock.tar tgtdock:local
```

Copy `tgtdock.tar` to the server. From the folder containing the archive, run:

```sh
docker load -i tgtdock.tar
```

Leave **Repository** set to `tgtdock:local` after importing the archive.

</details>

### 2. Configure the container

Copy [my-tgtdock.xml](unraid/my-tgtdock.xml) to `/boot/config/plugins/dockerMan/templates-user/` on the server. In Unraid, choose **Docker → Add Container → TgtDock**.

Reserve stable addresses for the server and the PC. **Both IPv4 fields below refer to Unraid.** You’ll enter the PC’s address when you create a disk.

| Template field | What to enter |
| --- | --- |
| Configuration | A private settings directory → `/config` |
| Virtual disks | A dedicated pool-only directory → `/disks` |
| Management IPv4 | Server address for the browser (`WEB_IP`) |
| Storage IPv4 | Server address for iSCSI (`ISCSI_IP`) |
| First-run setup code | At least 16 random characters, used once (`SETUP_CODE`) |
| WebUI port / iSCSI port | Defaults: `8326` / `3260` |

- **Directories:** Use separate, non-overlapping paths writable by UID `99` / GID `100`. Keep them off SMB and out of Mover, automatic permission resets and other apps’ reach.
- **Network:** Both addresses can be the same on a private LAN. Do not use `0.0.0.0`. Keep `host` networking and choose available ports.
- **Permissions:** Leave **Privileged** off. The template drops all capabilities and needs neither host devices nor the Docker socket.

<details>
<summary>Use more than one storage location</summary>

Add another **Path** from a separate directory to `/disks/ssd` or `/disks/nvme`. A subdirectory alone does not count as another mapping.

Use ASCII letters, digits, `_` or `-` for the name. `default` is reserved.

</details>

### 3. Create the administrator

1. Start the container. Open `https://<WEB_IP>:<WEB_PORT>/` (default port `8326`). Adjust the Unraid WebUI shortcut if you changed the address or port.
2. TgtDock generates a self-signed certificate on first start. **Before signing in**, compare the browser’s SHA-256 fingerprint with the result of this command on the server. Substitute your actual configuration path.

   ```sh
   openssl x509 -in /mnt/user/appdata/tgtdock/.tgtdock/cert.pem -noout -fingerprint -sha256
   ```

3. Enter the **Setup code** and create a separate **administrator password** (12–128 UTF-8 bytes).
4. **Before connecting a PC**, clear `SETUP_CODE` in the Unraid template and choose **Apply**. Anyone with Docker or template access may be able to read it.

<details>
<summary>Change languages or start TgtDock automatically</summary>

- Choose **English** or **한국어** on the setup or sign-in screen or in the dashboard header. Korean is the initial choice only when it is the browser’s primary language. A manual choice persists per browser and management address unless local storage is blocked.
- One administrator session can be active at a time. It expires after one hour.
- Unraid’s **Docker → Autostart** starts the container with Docker. Make sure the storage mappings are available first. Automatic reconnection on the PC is a separate setting.

</details>

## Create your first disk

### Get two values from the PC

The **initiator IQN** identifies the PC. The **target IQN** identifies the disk. For now you need the PC’s initiator IQN and IPv4 address.

- **Windows**
  - Press `Win + R` and run `iscsicpl`. Under **Configuration → Initiator Name**, copy the full value starting with `iqn.`
  - Run `ipconfig` and find the IPv4 address of the adapter that reaches Unraid.
- **Linux**
  - Install `open-iscsi`, then copy only the value after `InitiatorName=` in `/etc/iscsi/initiatorname.iscsi`.
  - Run `ip -4 route get <ISCSI_IP>` with the storage server’s IP. Look for the address after `src`.

### Publish the disk in TgtDock

1. Choose **New disk**. Enter a name, location and virtual size. Start with **Single RAW image**.
2. Select the PC’s OS under **Connection instructions**. Enter the initiator IQN in lowercase and the IPv4 address without a port. Both must match what the server sees.
3. Create a unique **CHAP secret** for this disk: 12–16 letters and digits. Save it now. **The dashboard will not show it again.**
4. Choose **Create offline disk**. Confirm the authorized PC, then choose **Publish disk**.

When the status reads **Waiting for PC**, leave the disk panel open. It has the connection values you’ll need next.

## Connect from Windows

Press `Win + R` and run `iscsicpl` to open **iSCSI Initiator**. Copy the values from **your disk panel**, not the [example panel](docs/images/guide.png).

1. **Discovery → Discover Portal:** Enter the portal address and port. If the portal is already listed, refresh it instead.
2. **Targets:** Select the matching target IQN and choose **Connect**. **Inactive** is normal before login.
3. To reconnect at startup, select **Add this connection to the list of Favorite Targets**. Choose **Advanced** before clicking OK.
4. Select **Enable CHAP log on**. Fill in these two fields:

   | Windows field | Value |
   | --- | --- |
   | Name | Replace the prefilled initiator IQN with the **CHAP username** from TgtDock. |
   | Target secret | The disk’s saved **CHAP secret**, not your administrator password. |

5. Choose **OK** in both windows. Look for **Connected** in TgtDock. If you enabled reconnection, also check the IQN under **Favorite Targets**.

> [!CAUTION]
> In Disk Management, match the disk number and capacity first. **Only initialize a new, empty test disk.** Never initialize or format an existing disk after reconnecting.

## Connect from Linux

**Debian and Ubuntu preview.** You need both `open-iscsi` and kernel support for `iscsi_tcp`. Some WSL kernels lack this transport.

<details>
<summary>Discover the target, configure CHAP, log in and disconnect safely</summary>

1. Select **Linux · Debian / Ubuntu** under **Connection instructions**. This changes the guidance, not permissions. Run the commands on the Linux PC; TgtDock cannot run them for you.
2. Use **Connect with Open-iSCSI** to discover new targets only. The guide assumes one TCP path on the default interface. Check the target IQN and portal group `1`.
3. While disconnected, locate the matching node file under `/etc/iscsi/nodes` or `/var/lib/iscsi/nodes`. Proceed only if exactly one path matches. Open that file with `sudoedit`. Do not edit the global defaults.
4. Set `node.session.auth.authmethod` to `CHAP` and `node.session.auth.username` to the displayed CHAP username. Enter the disk secret in `node.session.auth.password`. Restrict access to the file: the secret is plaintext. Never put it on the command line.
5. Log in to that target. Match the portal, target IQN, LUN `1` and capacity before mounting. Login does not mount a filesystem. Never format an existing disk.
6. To disconnect, close applications and unmount every filesystem on the disk. Log out of that target only. Confirm the session is gone on both the PC and TgtDock before unpublishing. For a manual reconnect, reuse the existing node record.

</details>

<details>
<summary>Set up automatic login and mounting at boot</summary>

**Automatic login:** Test manual login and disconnect safely first. The startup command in the disk panel sets `node.startup` to `automatic` for that target, portal and interface only. To undo it, use the same command with `-v manual`.

Check `systemctl is-enabled open-iscsi.service`. If disabled, review other automatic targets before enabling the service.

**Automatic mounting:** Reconnect and match the LUN to the filesystem UUID and type in `lsblk`. Stop if anything is ambiguous. Add just one entry to `/etc/fstab`, replacing the UUID, empty mount directory and filesystem type below:

```fstab
UUID=<UUID> /mnt/storage ext4 _netdev,nofail 0 0
```

`_netdev` marks a network disk. `nofail` lets boot continue even if mounting fails. Run `sudo findmnt --verify` before rebooting. After reboot, use `findmnt --mountpoint /mnt/storage -o TARGET,UUID` with your own path. Otherwise writes may land on the local disk.

</details>

## Troubleshooting

| Symptom | Check first |
| --- | --- |
| Dashboard won’t open | Container status and logs → server address → HTTPS port `8326` |
| Cannot add a portal | Use the storage address and iSCSI port `3260`, not the management port. |
| No targets listed | Disk published → PC address and initiator IQN match → refresh the portal |
| CHAP login fails | Replace the PC’s IQN in **Name** with the disk’s CHAP username. |

If you changed the ports, use the values from the template instead of these defaults.

<details>
<summary>The Unraid server address changed</summary>

1. If a write was interrupted, read the recovery steps below first. Disconnect all clients safely. Never remove an active portal.
2. Reserve the new address. In **Docker → TgtDock → Edit**, update only the affected `WEB_IP` and/or `ISCSI_IP`. Keep the original directory mappings. Apply and confirm the container starts.
3. Changing the management address does not replace the certificate. If the IP no longer matches, stop before signing in and verify the server independently.
4. To regenerate the built-in certificate, disconnect clients and stop the container. Securely back up and move **both** `cert.pem` and `key.pem` out of the server directory mapped to `/config/.tgtdock`. Leave the directory and database intact. Restart and [verify the new fingerprint](#3-create-the-administrator).
5. If the storage address changed, add the new portal on the PC. Verify the original target IQN and Favorite Targets. Retire the old portal only if no other targets use it.

</details>

<details>
<summary>Windows lost a target after reboot or still shows a session</summary>

Open **Missing target or interrupted write?** in the disk panel for commands specific to your disk. Run the [helper](windows/TgtDock.ps1) in elevated PowerShell at the project root. The following values are examples:

```powershell
$portal = '192.0.2.1:3260'
$target = 'iqn.2026-01.local.tgtdock:0123456789abcdef0123456789abcdef'
.\windows\TgtDock.ps1 -Action Refresh -Portal $portal -Target $target
```

`Refresh` refreshes a registered portal only if the target is missing. Add a missing portal first. The helper never logs in or disconnects a session.

**After disconnecting**, check for a remaining target connection, session or iSCSI disk. The helper checks up to 16 times at one-second intervals.

```powershell
.\windows\TgtDock.ps1 -Action CheckLogout -Portal $portal -Target $target
```

If the connection persists, check for open files and automatic login. Do not force removal.

</details>

<details>
<summary>A write was interrupted, storage is read-only or the disk needs review</summary>

- **Interrupted write:** Pause new writes. Keep other clients off the disk. Restore the original target and let the original client resolve pending I/O. Check storage events, the volume and affected files against backups or known hashes. Reconcile uncertain writes in the application. Never blindly replay them or shorten system-wide timeouts.
- **Read-only:** Restore the original mount and write permissions. Even if other locations still work, disconnect all clients before restarting.
- **Needs review:** After interrupted single RAW creation or growth, startup can return the disk to **Offline** only if its identity and size match. Verify the final size before publishing. If still blocked, keep the original files and configuration together. Check logs and consistent backups. Do not edit SQLite or recreate the disk.

</details>

## Operate safely

- **Unpublishing keeps the file. Deleting a disk destroys its data.** Before unpublishing, updating, stopping or restarting, disconnect the client and confirm both sides show no session.
- **Back up configuration and disks together** with clients disconnected and the service stopped. Protect `.tgtdock` directories: they contain the TLS private key and recoverable CHAP secrets. Never move or edit active images. Restoring to a different inode requires review.
- **Watch free space on each storage device.** User-share totals can exceed the space on one backing disk. Server support for hole punching does not guarantee Windows reclaim.

<details>
<summary>Compare duplicates and quarantine unregistered images</summary>

**Storage → Review images** lists only direct `.raw` files in verified writable `.tgtdock` directories. An orphan has no matching disk record. That does not mean it is unwanted. Check backups and recover incomplete configuration first.

- **Find duplicates** compares equal-size images byte for byte, including logical zeros. Run it off peak. Registered offline disks may appear but cannot be removed here. Published disks, unavailable mounts and unsafe files are excluded.
- **Quarantine** moves an orphan on the same storage without freeing space. **Restore** returns it to the original name without overwriting another file. It does not register or publish the disk.
- **Delete** works only in quarantine. Entering the exact original filename permanently removes the file. Space returned depends on snapshots and shared blocks.

Refreshing or stopping comparison returns to inventory. Compare again after changes. Keep external writers out; locks are advisory. Image review never scans inside the client filesystem, shares blocks or deletes files automatically.

</details>

<details>
<summary>Split images and expand a connected disk · experimental</summary>

**Splitting is not redundancy.** A missing or replaced part prevents publication. Never substitute an empty file, run Mover or downgrade to a build without split support.

- Under **New disk → Split image**, select a maximum part size (1, 4, 16 or 64 GiB) and one or more writable mappings on distinct filesystems. At the default 4 GiB, a 500 GiB disk creates 125 sparse files. The PC sees one disk.
- TgtDock assigns whole parts by available space. One location can fill up even with free space elsewhere. There is no automatic rebalancing or conversion of existing disks.
- The limit is 4,096 parts per disk, subject to memory and one open file descriptor per published part. Image review excludes `.part` files.

In **Expand disk**, enter the new **total size**, not the amount to add. Growth is irreversible. Disconnect and unpublish single RAW disks first.

Split disks can stay connected while TgtDock appends parts without moving existing data. If needed, choose **Action → Rescan Disks** in Windows Disk Management or rescan the correct SCSI disk on Linux. Verify identity and size, then extend the partition and filesystem on the PC. Never reinitialize the disk.

If growth was interrupted, check the dashboard before retrying. Before the new layout is saved, restart restores the old capacity; unused files may remain. A saved layout never shrinks automatically. If live and saved sizes differ, stop writes, disconnect safely, unpublish and republish.

[Split storage tests](docs/validation.md#split-image-checks) · [Online growth tests](docs/validation.md#online-split-expansion)

</details>

<details>
<summary>Deduplicate Btrfs blocks and schedule optimization · experimental</summary>

Test only on a **direct Btrfs mount**, not an Unraid user share. Open **Storage → Btrfs block deduplication**.

| Action | What it does |
| --- | --- |
| Analyze duplicates | Scans all eligible data without sharing blocks or consuming change records. |
| Optimize now | Checks matching data again and shares identical ranges within and between registered images on each mount. Later writes remain independent. |
| Automatic optimization | Off by default. Run after a period without a connection or at a fixed time each day. |

**PC connections take priority.** Connected disks are skipped. A successful login to a selected disk stops the whole job. Discovery and failed logins do not. The first I/O may wait for an in-flight operation.

- Closing the browser does not stop the job. Disk changes and image review are blocked during a run. Stopping preserves shared blocks but not the scan position.
- **When idle:** Time starts after disconnection. Try 10 minutes initially. Offline disks qualify; an inactive but connected PC does not. Reconnecting or restarting the service resets timers. TGT is checked about every 10 seconds. Drive standby is not guaranteed. Stopping a job suppresses automatic retries until the next idle cycle.
- **Run every day:** Set the time and zone, for example `04:00` in `Asia/Seoul`. The saved zone applies even when you travel. Missed runs are not replayed. A missing daylight-saving minute is skipped and a repeated minute runs at most once.
- **Scan history:** After the first optimization, subsequent runs use each disk’s records to check changes and confirm matches. Growth, missing records or untracked writes can force rescans. Appending parts retains existing part records. Upgrading from the old per-mount cache requires one initial rebuild per disk.
- **Cache space:** Allow about 256 MiB per TiB indexed, 2 MiB per TiB of virtual capacity and temporary replacement space under `/config/.tgtdock`. Fingerprints and positions persist across restarts. Cache write failure does not undo sharing.

The scanner compares aligned, nonzero 64 KiB blocks and indexes at most 1,048,576 distinct fingerprints per mapping. Matched bytes include existing shared blocks, not just new savings. [Validation limits](docs/validation.md#btrfs-maintenance-checks)

</details>

## Project information

[Changes](CHANGELOG.md) · [Contributing](CONTRIBUTING.md) · [Private security reports](SECURITY.md) · [CI](.github/workflows/ci.yml)

TGT handles disk I/O. The Rust service stores settings in SQLite and serves the React dashboard. See the [specification](docs/spec.md), [validation plan](docs/validation.md) and [release checklist](docs/tasks/initial-release.md).

### Licensing

Original TgtDock code is [MIT licensed](LICENSE). The separate TGT programs, [patch](docker/tgt.patch) and associated TGT headers are **GPL-2.0-only**. Review the [third-party notices and source instructions](THIRD_PARTY_NOTICES.md) before redistributing a build.
