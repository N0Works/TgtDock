# TgtDock

**English** · [한국어](README.ko.md)

**Turn storage on a Docker host into an iSCSI disk for your PC.** TgtDock stores each virtual disk in files on the server. Manage connections in the web dashboard. Windows sees a disk in Disk Management, not a shared folder.

[Install](#install-with-docker) · [First disk](#create-your-first-disk) · [Windows](#connect-from-windows) · [Linux](#connect-from-linux) · [Help](#troubleshooting)

> [!WARNING]
> **Preview: use disposable test data only.** Connect one PC per disk.
> Keep iSCSI on a trusted private network. CHAP authenticates the client but does not encrypt disk traffic.

![TgtDock dashboard showing connection status, authorized PCs, allocated space and free storage](docs/images/dashboard.png)

In this example, **Build cache** appears as a **128 GiB** disk on the PC but uses **26 GiB** on the server. Thin provisioning does not reserve the rest. Watch free space on the server, too.

<details>
<summary>What has been tested?</summary>

- **Windows:** On a private test build, [four Unraid mappings](docs/validation.md#windows-reclaim-on-four-unraid-mappings) each reclaimed 1 GiB after file deletion, before manual ReTrim. Sparse creation alone does not guarantee reclaim. The PC [reconnected automatically after reboot](docs/validation.md#windows-restart-with-probes-enabled). After explicit logout and a [container restart](docs/validation.md#clean-container-restart-with-a-saved-windows-target), we reconnected manually.
- **Linux:** Both [Debian 13 on VM loopback](docs/validation.md#debian-kernel-initiator-test) and [Ubuntu 24.04 in a VM connected to Unraid](docs/validation.md#ubuntu-kernel-initiator-on-unraid) passed ext4 I/O, `fstrim`, offline expansion and automatic login after reboot. Ubuntu also mounted by UUID at boot. The guest used NAT and a non-default iSCSI port, not a separate physical Linux PC. [Reproduce the Debian test on Windows](docs/validation.md#reproduce-on-windows).
- **Experimental:** In [one Windows trial on Unraid](docs/validation.md#windows-split-disk-on-two-unraid-filesystems), a split disk grew from 9 to 12 GiB while connected. We extended NTFS separately and verified the data after restart. A separate [Unraid Btrfs trial](docs/validation.md#btrfs-sharing-and-schedules-on-unraid) verified shared blocks, independent writes, login priority and scheduled runs on one directly mounted pool.

</details>

## Install with Docker

These examples use Bash and Docker Engine on an x86-64 Linux host. Unraid was one [test environment](docs/validation.md#candidate-gui-trial), not a requirement. Already running TgtDock? [Create your first disk](#create-your-first-disk).

### 1. Choose an image

Choose a `linux/amd64` runtime from [Docker Hub](https://hub.docker.com/r/ahhgo326/tgtdock/tags). Replace `VERSION` with its exact tag. There is no `latest` tag. Tags ending in `-source` contain sources, not the server.

```sh
export TGTDOCK_IMAGE=ahhgo326/tgtdock:VERSION
```

**Building instead?** From a trusted [GitHub checkout](https://github.com/N0Works/TgtDock), run this in the directory containing `Dockerfile` with BuildKit enabled:

```sh
docker build -t tgtdock:local .
export TGTDOCK_IMAGE=tgtdock:local
```

<details>
<summary>Build on another computer for an x86-64 Linux host</summary>

On the build machine:

```sh
docker build --platform linux/amd64 -t tgtdock:local .
docker save -o tgtdock.tar tgtdock:local
```

Copy `tgtdock.tar` to the server. From the folder containing the archive, run:

```sh
docker load -i tgtdock.tar
export TGTDOCK_IMAGE=tgtdock:local
```

</details>

### 2. Configure the container

Prepare two separate private directories on persistent storage. For a **new installation only**, create them under `/srv` as follows. Stop if the parent already exists. Do not reset permissions on existing data.

```sh
sudo mkdir -m 700 /srv/tgtdock &&
  sudo install -d -m 700 -o 99 -g 100 /srv/tgtdock/config /srv/tgtdock/disks
```

The image runs as `99:100`. Keep `/config` (database, credentials and certificate) and `/disks` (disk images) writable by that account and out of network shares. Check the intended filesystems are mounted before every start. Use storage that supports sparse files.

Replace both addresses with **local IPv4 addresses of the Docker host**, not the PC. They can be the same on a trusted LAN. Host networking uses TCP `8326` for HTTPS and `3260` for iSCSI directly. Do not add `-p` or `ports:`. To change ports, set `WEB_PORT` and `ISCSI_PORT` in the container environment (1024–65535).

**Disk type.** Open a disk in the dashboard and choose **HDD** (default) or **SSD**. This changes what the server reports, not the backing storage or disk contents. The setting survives restarts. Published disks report the new type immediately without disconnecting clients. If Windows still shows the old type, close files, safely take the disk offline and reconnect its iSCSI session. Do not initialize or format it.

**Read pulse (experimental, off by default).** If reads occasionally stall, open the disk in the dashboard and choose **Use server default**, **On** or **Off** under **Read pulse**. The change applies to that disk without reconnecting and survives restarts. After a 1 ms gap following a read, TGT can send one small iSCSI message without requesting a reply. This adds some traffic and may not help every network. [Compare on a disposable disk first.](docs/validation.md#read-pulse)

New and existing disks follow the server default until overridden. To enable that default, use `-e TGTDOCK_READ_PULSE=1` with Docker Run or set `TGTDOCK_READ_PULSE=1` in the Compose environment. Any other value or no variable means off. Disconnect clients before recreating the container to change the default. Explicit disk settings still take precedence.

When a client answers a connection check, TGT keeps [queued responses](docs/validation.md#queued-responses-after-nop-out) moving and asks Linux to acknowledge the reply immediately. This may reduce [periodic read stalls](docs/validation.md#beta4-trial-1-ack-after-a-matching-probe-reply). It works independently of the read pulse setting.

For a [4 KiB read](docs/validation.md#beta4-trial-5-immediate-reads) from a single RAW file, TGT can return data directly from the Linux page cache. If the full read is not immediately available, a worker handles the request as usual. This needs no extra cache or configuration.

**TCP congestion control.** Leave `TGTDOCK_TCP_CONGESTION` unset or set it to `host` to keep the socket's original algorithm. To change the server default, set it to `reno` or `bbr`. The disk panel offers **Use server default** and the algorithms from this pair that Linux allows at startup. Switching takes effect on that disk's live iSCSI connections, independently of read pulse. It does not change the host or the dashboard's HTTPS connection. An unavailable disk choice stays saved but falls back to the server default. [Reno reduced long sequential stalls in one trial but sometimes slowed small reads.](docs/validation.md#tcp-congestion-control)

In the same Bash session, enter a random setup code of at least 16 characters from a password manager. Keep it for step 3. Docker administrators can read container environment variables. Do not save the code in the repository or `.env`.

```sh
export WEB_IP=192.168.1.10 ISCSI_IP=192.168.1.10
read -rsp 'SETUP_CODE: ' SETUP_CODE && export SETUP_CODE; echo
```

Choose **one** method. Do not share these directories between instances.

**Docker Run**

```sh
docker run -d --name tgtdock --network host \
  --cap-drop ALL --security-opt no-new-privileges=true --stop-timeout 60 \
  --mount type=bind,src=/srv/tgtdock/config,dst=/config \
  --mount type=bind,src=/srv/tgtdock/disks,dst=/disks \
  -e WEB_IP -e ISCSI_IP -e SETUP_CODE "$TGTDOCK_IMAGE"
docker logs tgtdock
```

**Docker Compose** — run from the directory containing [compose.yaml](compose.yaml) from the same revision:

```sh
docker compose up -d
docker compose logs tgtdock
```

<details>
<summary>Optional: existing Unraid hosts</summary>

If using the [example template](unraid/my-tgtdock.xml) instead, set **Repository** to the chosen runtime. Both IPv4 fields refer to the server. Enter the PC’s address later.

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

</details>

<details>
<summary>Use more than one storage location</summary>

Add another bind mount from a separate directory to `/disks/ssd` or `/disks/nvme`. A subdirectory alone does not count as another mapping.

Use ASCII letters, digits, `_` or `-` for the name. `default` is reserved.

</details>

### 3. Create the administrator

1. Open `https://<WEB_IP>:<WEB_PORT>/` (default port `8326`).
2. TgtDock creates a self-signed certificate on first start. **Before accepting the warning or entering credentials**, check the container logs from a trusted Docker session (on Unraid, **Docker → TgtDock → Logs**). Compare the latest `WebUI certificate SHA-256:` value with the **certificate** fingerprint in the browser’s certificate viewer, not the public key fingerprint. All 64 hexadecimal digits must match, ignoring case and separators. If you cannot verify a match, stop.

   On older builds without this log entry, check the certificate on the server instead. Substitute your configuration path.

   ```sh
   sudo openssl x509 -in /srv/tgtdock/config/.tgtdock/cert.pem -noout -fingerprint -sha256
   ```

3. Enter the **Setup code** and create a separate **administrator password** (12–128 UTF-8 bytes).
4. **Before connecting a PC**, run `unset SETUP_CODE` and recreate the container with the same image and both mounts. Restarting alone retains the code. Verify the fingerprint again, sign in with the administrator password and confirm the setup reminder is gone.
   - **Docker Run:** For the new, unused container only, run `docker stop tgtdock && docker rm tgtdock`, then repeat `docker run` without `-e SETUP_CODE`. Keep both host directories intact.
   - **Compose:** Run `docker compose up -d --force-recreate` in the same session. Keep the image and IP variables set for future Compose commands.
   - **Unraid template:** Clear the setup code and choose **Apply**. The output can reveal even a masked code. Keep it private.

<details>
<summary>Change languages or start TgtDock automatically</summary>

- Choose **English** or **한국어** on the setup or sign-in screen or in the dashboard header. Korean is the initial choice only when it is the browser’s primary language. A manual choice persists per browser and management address unless local storage is blocked.
- The dashboard and the [optional Windows client preview](client/README.md) each have one independent session. Signing in again replaces only that kind of session. Both expire after one hour or a server restart.
- On Unraid, **Docker → Autostart** starts the container with Docker, not the array. If the array does not start automatically after a host reboot, check the disk assignments and start the array in **Main**. Verify the storage mappings and published targets before reconnecting. In the [host reboot test](docs/validation.md#planned-unraid-host-reboot), both targets returned automatically after array start. Windows needed a manual login after explicit logout.

</details>

### Optional Windows x64 app

On a server with the Windows preview bundle, verify the HTTPS fingerprint **before downloading**. Choose the installer or portable EXE on the login page. Both request administrator privileges at launch. The installer offers English and Korean and adds a per-user Start menu shortcut. The finish page also offers a desktop shortcut.

The app searches the local network when it opens. Select an address under **Local network** or enter the address and port manually. TgtDock advertises its management endpoint via mDNS (UDP 5353) on the management interface. **Saved portal** entries come from Windows and assume management port 8326. Check the address and certificate fingerprint before signing in. See the [desktop workflow](client/README.md). Older servers without desktop login still work with the manual instructions below.

**Expand disk** changes the server capacity, not the Windows volume. Enter the new total GiB. For RAW, disconnect and unpublish first. For a connected split disk, choose **Check Windows disk** before expansion (experimental). The app does not format or resize Windows partitions.

## Create your first disk

### Get two values from the PC

The **initiator IQN** identifies the PC. The **target IQN** identifies the disk. For now you need the PC’s initiator IQN and IPv4 address.

- **Windows**
  - Press `Win + R`, type `iscsicpl` and press `Enter`. If Windows asks whether to start the Microsoft iSCSI service, choose **Yes**.
  - Under **Configuration → Initiator Name**, copy the full value starting with `iqn.`
  - In **Settings → Network & internet**, open the active connection’s properties and find its IPv4 address, or run `ipconfig`. With NAT, use the source address seen by the server, not the VM’s private address. Several PCs can share that address, so also verify the initiator IQN.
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

Press `Win + R`, type `iscsicpl` and press `Enter` to open **iSCSI Initiator**. If Windows asks whether to start the Microsoft iSCSI service, choose **Yes**. Copy the values from **your disk panel**, not the [example panel](docs/images/guide.png).

1. **Discovery → Discover Portal:** Enter the portal address and port. If the portal is already listed, refresh it instead.
2. **Targets:** Select the matching target IQN and choose **Connect**. **Inactive** is normal before login.
3. To reconnect at startup, select **Add this connection to the list of Favorite Targets**. Choose **Advanced** before clicking OK.
4. Select **Enable CHAP log on**. Fill in these two fields:

   | Windows field | Value |
   | --- | --- |
   | Name | Replace the prefilled initiator IQN with the **CHAP username** from TgtDock. |
   | Target secret | The disk’s saved **CHAP secret**, not your administrator password. |

5. Choose **OK** in both windows. Look for **Connected** in TgtDock. This confirms an iSCSI session, not that the disk is online or a volume is ready. If you enabled reconnection, also check the IQN under **Favorite Targets**.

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

`_netdev` marks a network disk. `nofail` lets boot continue even if mounting fails, but Open-iSCSI may still spend time trying to log in. Run `sudo findmnt --verify` before rebooting. After reboot, use `findmnt --mountpoint /mnt/storage -o TARGET,UUID` with your own path. Otherwise writes may land on the local disk.

</details>

## Troubleshooting

**Waiting for a client reply** appears after two unanswered probes. **Last contact** shows when the server last received a login, command, data or valid probe reply, not when a write reached storage. Recent I/O refers to the last ten seconds. A stalled session still owns the disk. Even the same PC may need to retry after the old session ends, normally about 30–40 seconds after it stopped responding. Check the target, disk and pending writes on the PC before resuming. Do not blindly repeat a write that lost its reply.

Open **Recent events** above the disk list to distinguish a client logout from a lost connection, a disk error or an engine outage. Each entry shows the last occurrence in UTC and a count. For a failed write or flush, pause writes and check the indicated storage before retrying. Reconnecting does not prove the data was saved.

The last 128 event groups stay in `/config` across normal restarts. Dashboard checks report changes they observe. A crash, full queue or unavailable history can leave gaps. Check container logs for collection warnings. No notifications leave the container.

| Symptom | Check first |
| --- | --- |
| Dashboard won’t open | Container status and logs → server address → HTTPS port `8326` |
| Cannot add a portal | Use the storage address and iSCSI port `3260`, not the management port. |
| No targets listed | Disk published → PC address and initiator IQN match → refresh the portal |
| CHAP login fails | Use the disk’s CHAP username in **Name**, not the PC’s IQN. Check **Target secret** for the saved 12–16 ASCII letters or digits, with no spaces. |

If you changed the ports, use the values configured on the container instead of these defaults.

<details>
<summary>The server address changed</summary>

1. If a write was interrupted, read the recovery steps below first. Disconnect all clients safely. Never remove an active portal.
2. Reserve the new address. Update the affected `WEB_IP` or `ISCSI_IP` and recreate the stopped container with the original directory mappings. Confirm it starts.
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

`Refresh` updates the registered IP **and port** once, only if the exact IQN is missing. If two portals share an IP, use the port shown for this disk. Keep the other registration. If the portal is missing, add it first. The helper never logs in or disconnects a session.

Windows can list the same target under different ports on one IP. Both commands stop if Windows cannot confirm a single address and port for that IQN. Compare all three values with the disk panel before proceeding. A failed check does not mean the disk is safe to remove.

**After disconnecting**, check for a remaining target connection, session or iSCSI disk. The helper checks up to 16 times at one-second intervals.

```powershell
.\windows\TgtDock.ps1 -Action CheckLogout -Portal $portal -Target $target
```

- **Disk busy:** Close apps and open files. Wait for writes to finish and check automatic login. If Windows still refuses logout, match the target IQN, LUN 1 and disk serial. Only after a clean volume dismount, take that disk alone offline in Disk Management and retry disconnecting. If identification or dismount fails, stop. Never force removal.
- **Connected but no volume:** Login does not mean the disk is online. Recheck the same identifiers before bringing that disk online. Verify the original partitions, filesystem and files. Do not initialize or format it.

</details>

<details>
<summary>A write was interrupted, storage is read-only or the disk needs review</summary>

- **Interrupted write:** Pause new writes. Keep other clients off the disk. Restore the original target and let the original client resolve pending I/O. Check storage events, the volume and affected files against backups or known hashes. Reconcile uncertain writes in the application. For a write across split parts, TgtDock keeps a temporary recovery record beside the first part. Keep it with all the original parts. Publication can finish an interrupted write even if the client never saw success. If verification fails, leave the disk offline and preserve the record for review. Split LUNs advertise 16 MiB transfers and one discard range per command. Boundary writes need extra free space and a filesystem with verifiable file identity. Never blindly replay writes or shorten system-wide timeouts.
- **Engine failure:** Docker health checks report whether TGT responds, not whether every disk is usable. After a confirmed engine exit, TgtDock tries one restart after three seconds. A hung engine is not forcibly restarted. A disk with an unresolved session or recovery record stays out of service. Check the client and storage, then unpublish and republish only after resolving any pending writes. Another engine exit requires operator intervention.
- **After a restart:** A dashboard warning distinguishes an unexpected stop, interrupted recovery and missing shutdown records. A normal stop does not prove every application write reached storage. Only verified, previously published disks return automatically. If the configuration is missing or damaged, restore it with the matching storage. Never start over with an empty database.
- **Interrupted deletion:** TgtDock will not retry deletion automatically. Keep the configuration, surviving files and backups together. Do not recreate missing parts or edit the database. A remaining disk entry does not mean its data still exists. With all clients disconnected and TgtDock stopped, preserve the failed set. Follow the [isolated restore procedure](docs/validation.md#live-mount-change-and-cold-restore) using configuration and **all** mappings from one verified pre-deletion backup. Rolling back also affects unrelated disks.
- **Read-only:** Restore the original mount and write permissions. Even if other locations still work, disconnect all clients before restarting.
- **Needs review:** After interrupted single RAW creation or growth, startup can return the disk to **Offline** only if its identity and size match. Verify the final size before publishing. If still blocked, keep the original files and configuration together. Check logs and consistent backups. Do not edit SQLite or recreate the disk.

</details>

## Operate safely

**Offline snapshots.** Disconnect and unpublish first. Under **Snapshots**, create and verify a snapshot before relying on it. Every backing location must support Reflink and linking unnamed files. There is no full-copy fallback. Snapshots share the underlying storage, and later writes can consume more space. Keep a separate backup. A snapshot taken before disk expansion cannot be restored to shrink the disk.

For restore or deletion, enter the disk name and snapshot ID. Restore keeps the current data as a separate **Before restore** snapshot and leaves the disk offline. Review the data before setting a new integrity baseline or publishing. If restore was interrupted, preserve all parts and `/config` together for recovery. Do not rename files or recreate the disk. Delete snapshots explicitly before deleting a disk.

**Offline integrity check.** Disconnect and unpublish the disk. Only after checking the data independently, enter the disk name to set a baseline. Compare later to find changed 1 MiB blocks. The first 16 offsets appear in MiB. This does not repair data or check the guest filesystem. A cancelled or interrupted check is incomplete. Only an explicit new baseline clears previous differences. Publishing (even without confirmed writes), growing or restoring makes the old baseline unusable. Allow up to 40 MiB per TiB of nonzero blocks in `/config` for each generation, including temporary overlap when replacing it.

- **Unpublishing keeps the file. Deleting a disk destroys its data.** Before unpublishing, updating, stopping or restarting, disconnect the client and confirm both sides show no session.
- **Back up configuration and disks together** with clients disconnected and the service stopped. Protect `.tgtdock` directories: they contain the TLS private key and recoverable CHAP secrets. Never move or edit active images. Restoring to a different inode requires review.
- **Watch free space on each storage device.** User-share totals can exceed the space on one backing disk. Server support for hole punching does not guarantee Windows reclaim.

<details>
<summary>Low space and emergency recovery</summary>

TgtDock warns below 10% free or at 80 MiB or less. At 64 MiB or less it blocks creation and growth, even with thin provisioning confirmed. Existing disks stay connected, but writes can fail. Free more than 72 MiB in total to lift the block. The warning clears above both 12% and 88 MiB.

On an independent direct filesystem, use **Reserve 16 MiB** while more than 96 MiB is free. **Release reserve** returns that space for recovery. Check the measured gain, free more space and reserve it again manually. If the service started with a full disk, verify target status after release. Never rename or delete `.reserve` yourself. This cannot guarantee space for filesystem metadata or prevent other programs from using the released blocks. Shared and unverified mappings may not offer this feature.

</details>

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

- **Windows:** Online split expansion is experimental. TgtDock appends parts without moving existing data. If needed, choose **Action → Rescan Disks** in Disk Management.
- **Linux:** Online split expansion has not been verified. If connected, unmount all filesystems on this disk and log out of the target. Stop if the disk is busy. Unpublish the disk, expand it offline, then publish and reconnect.

On either client, verify the disk identity and new size before extending the partition and filesystem. Never reinitialize the disk.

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
