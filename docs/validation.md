# TgtDock validation plan

**Status: partial field validation.** The [Windows reclaim matrix](#windows-reclaim-on-four-unraid-mappings) covers four mappings on one Btrfs pool and one XFS array disk. It does not establish compatibility with other filesystems, placement policies or clients. Use a separate Windows PC and disposable storage on an isolated network. Never initialize an existing disk or fill a production pool.

Record the host OS, Docker, TGT and client versions, container image digest, runtime UID/GID and capabilities, network mode, backing filesystem, mapping type and any storage migration policy. For each check record the expected and observed results, a UTC timestamp, and pass, fail, or not tested. Redact secrets and personal identifiers.

## Windows launch and LAN discovery

**2026-12-28T23:50:42Z — local build and isolated search only.** Windows release tests passed (7), as did the Linux suite (28 passed, disposable Btrfs test skipped) and Clippy on both platforms. A Linux test harness used the server publisher and client browse and merge functions in an isolated network namespace with two virtual interfaces. It found the custom port, deduplicated the matching portal and retained a separate portal hint. This excludes Windows portal enumeration. The local NSIS build reported two installer and two uninstaller language tables. Extracted client and notice bytes matched the portable bundle. PE inspection confirmed ten icon sizes and the client elevation manifest. The following live checks remain open.

1. Build the Windows package. Inspect the portable PE for the administrator manifest and icon group 1. Verify the installer icon and bundle checksums. On a disposable Windows VM, test both languages, both desktop shortcut choices, an existing same-name link, uninstall language and shortcut removal. Verify that the installed executable matches the portable SHA-256 and both prompt from a non-elevated shell. Cancel elevation and confirm no application starts.
2. On an isolated LAN, start a test server with a custom web port and two interfaces. Check that only the management network receives the DNS-SD record. Check withdrawal on shutdown. With multicast unavailable, check that HTTPS and manual login remain available.
3. Test startup and repeat search with duplicate advertisements, two servers, a registered portal with no advertisement, and no results. Confirm that search leaves typed text alone, changing the selected endpoint clears secrets and a wrong pin prevents credential submission. Compare portal and session lists before and after search. Do not use active disks.

## Release readiness after the eleven trials

**Recommendation: keep the disposable-data preview. Do not promote this build to stable.** The [preview checklist](tasks/initial-release.md) covers specific workflows, not every host or failure mode. Unraid was one field test environment. The [local builds](#local-candidate-pair) and [GUI trial](#candidate-gui-trial) are distinct from the operating installation.

### Before a stable release

| Priority and evidence | What remains to be demonstrated |
| --- | --- |
| **1. Ship the correct listener behavior — candidate passed locally.** The [portal collision regression](#portal-collision-regression), [Dockerfile baseline](#dockerfile-baseline-and-regressions) and [final local pair](#local-candidate-pair) are separate from the operating build, which can briefly open wildcard listeners on conflict. | Run [CI](../.github/workflows/ci.yml) on the reviewed release revision. Retain the source, notice and isolated listener checks for any changed build. Do not create a conflict on the operating server. |
| **2. Demonstrate recovery without misdirected I/O (2.3, 2.A) — passed in isolation.** [RAW create/grow](#recovery-regression-checks), [interrupted operations and capacity errors](#isolated-interruption-and-recovery-trial), [live mount change and cold restore](#live-mount-change-and-cold-restore) covered the required cases. | Preserve those checks. The restore used complete offline filesystem images, not arbitrary file-level copies or automatic undelete. No production mount changes or power loss were tested. |
| **3. Verify client setup after deployment.** The [GUI trial](#candidate-gui-trial) covered disk provisioning and Windows connection (3.2, 3.A). The [claim review](#support-claim-review) covers the preview scope (3.B). | Both [Debian deployments](#two-vm-debian-integrity-trial) passed discovery, clean reconnection and container recreation. Keep the claim specific to the tested configuration. The first VM stall was not a successful recovery test. |

Use the verified candidate for the remaining checks. A local pass is not permission to deploy, tag or publish. Follow the [release procedure](#docker-hub-release-checks) separately.

### Docker Run and Compose examples

**2026-12-16T00:42:21Z — local startup passed with isolation overrides.** The English and Korean installation commands matched and passed Bash syntax checks. Docker Compose 5.6.0 rendered [compose.yaml](../compose.yaml) with both bind sources, automatic path creation disabled, host networking, dropped capabilities, no-new-privileges and a 60-second stop timeout. It rejected a missing image or either missing IP. A synthetic setup code was present during enrollment configuration and absent when unset.

On Docker Desktop Engine 29.8.2 (`linux/amd64`), exercised both launch methods with the [Debian trial runtime](#local-candidate-pair) (`089af031…`). Used isolated names, `network=none`, loopback and two disposable tmpfs mounts instead of the host network and persistent host paths. Each process ran as `99:100`, logged the certificate fingerprint without the setup code, listened on 8326 and 3260, and exited with code 0. Removed both containers. This checks startup, not host networking, persistent bind permissions, enrollment, remote discovery or file integrity on another Linux host.

### Two-VM Debian integrity trial

**2026-12-16T03:39:10Z to 2026-12-16T04:02:10Z — both deployment paths passed after an initial VM stall.** Two fresh Debian 13.8 x86-64 guests (kernel `6.12.121+deb13-amd64`, VirtualBox 7.2.8) used a dedicated internal network for HTTPS and iSCSI. NAT was for setup and loopback-only SSH management. No host disks, shared folders or existing targets were involved. Server: Docker Engine and CLI `26.1.5+dfsg1-9+deb13u1+b1`, Compose `2.26.1-4`, ext4 storage. Client: Open-iSCSI `2.1.11-1+deb13u2`, e2fsprogs `1.47.2-3+b12`. The server's loaded image config `sha256:07a2757ffb626f92176f9dc6c7b92feda83001cdc6a234ca81f17396fb0d95f8` and all ten layers matched the [local candidate](#local-candidate-pair) (`089af031…`, patched TGT 1.0.99). No registry pull was tested.

- **Deployment.** Ran the [Docker Run example](../README.md#install-with-docker) and [Compose file](../compose.yaml) separately with private, non-overlapping persistent bind directories (`0700`, `99:100`). Used a separate host directory prefix for Docker Run. Checked host networking, specific listeners on 8326 and 3260, image user, all capabilities dropped, no privileged mode, no-new-privileges and 60-second stop timeout. The daemon warned about the deprecated colon separator in `no-new-privileges:true`. The [Engine parser](https://github.com/moby/moby/blob/v26.1.5/daemon/daemon_unix.go) still accepted it. The [subsequent local regression](#local-candidate-pair) covers the corrected `=` form, not a repeat of this VM trial.
- **Enrollment.** Compared the logged SHA-256 with the TLS leaf, enrolled through the HTTPS API, removed the setup code and recreated the container. The certificate stayed the same, password login worked and `setup_code_present` cleared. The independent client verified the served fingerprint, discovered exactly the expected target and logged in with CHAP. The dashboard and TCP peer agreed; unpublish while connected returned 409. This was not a browser test.
- **Initial failure.** With two server vCPUs, a guest scheduling stall delayed container cleanup. During a later read-only blank check, VirtualBox recorded a missing heartbeat for about 143 seconds and Debian reported an RCU stall. The initiator logged a ping timeout and read errors. It reconnected automatically; the client had zero writes, no pending I/O and the RAW file still had zero allocated blocks. Logged out normally and confirmed no session on either end before stopping. No disk had been formatted. This attempt failed. The timing evidence does not establish a root cause or prove interrupted-write recovery.
- **Retest.** Shut down the server guest normally and restarted it with one vCPU. Both paths then passed with no further observed guest timing stalls or client I/O errors. On each fresh 1 GiB LUN, checked portal, target, session, LUN 1, serial, capacity, no existing mounts or signatures and a full zero read before GPT and ext4 creation. Wrote a distinct 64 MiB random file, flushed and hashed it. Each clean unmount and logout removed the client LUN and active session on both ends. Verified the same partition UUID, filesystem UUID and file SHA-256 after login and again after replacing the container while disconnected. The complete RAW SHA-256 before and after replacement matched for each disk. Both retained their published IQN, certificate and administrator credentials.

| Launch method | Final file check (UTC) | File SHA-256 at write and both readbacks | Allocated bytes after each logout |
| --- | --- | --- | ---: |
| Compose | 2026-12-16T03:59:14Z | `00b3fc82b31b7dc077771735891f16524144ae235cfe7f6c8eb354041647d4fe` | 101695488 |
| Docker Run | 2026-12-16T04:00:11Z | `ea0192ede2af427ec8d7079c84ae8a3a58bd04e5cc899b4a4c5c7ea39d716531` | 101695488 |

Unpublishing left each image intact. Final container stops returned 0. Verified zero remaining sessions, listeners and test containers, then shut down and removed both VMs and their media. These checks cover clean reconnection and persistent binds on this VM pair, not power loss, automatic boot mounting or sustained load.

### Support claim review

**2026-12-16T00:23:03Z — preview scope verified.** Compared [product scope](../PRODUCT.md), the [dashboard contract](spec.md#capacity-and-dashboard), both READMEs and both dashboard languages with the trials below. Evidence spans multiple builds; it does not replace validation of the release revision.

| Claim | Evidence and limit |
| --- | --- |
| Service, session and storage status | [Live dashboard](#unraid-installation-and-live-webui-checks) compared refreshes, virtual size, allocated blocks and available space. [Daemon loss](#isolated-interruption-and-recovery-trial) produced unknown status; [mount substitution](#isolated-interruption-and-recovery-trial) blocked unsafe actions. The [GUI trial](#candidate-gui-trial) matched the session to TGT and the TCP peer. Polling is not instantaneous; a session is not a disk or filesystem readiness check. |
| Windows provisioning and recovery | [First use](#candidate-first-use-on-unraid) exercised GPT metadata, not file recovery. [Windows I/O](#windows-reconnect-field-check), [reclaim](#windows-reclaim-on-four-unraid-mappings), [restart](#windows-restart-with-probes-enabled) and [portal identity](#windows-portal-identity) have separate fixtures. No multipath, general reclaim or live write recovery guarantee. |
| Image management and maintenance | [Image review](#image-review-checks) covers eligibility, exact comparisons and quarantine. [Split storage](#split-image-checks) and [Btrfs](#btrfs-maintenance-checks) are experimental. Configuration limits are not stress-test results. See the remaining checks below. |
| Linux preview | [Debian](#debian-kernel-initiator-test) and [Ubuntu](#ubuntu-kernel-initiator-on-unraid) exercised offline growth. The two `linux.liveGrow` prompts and READMEs now direct users to offline growth. [libiscsi](#online-split-expansion) and [Windows](#windows-split-disk-on-two-unraid-filesystems) do not establish live expansion on a mounted Linux filesystem. No server behavior changed. |

### Follow-up by support scope

- **Windows:** The [same-address, different-port test](#windows-portal-identity) covers two IPv4 registrations with one endpoint per IQN, not multipath or multiple endpoints for one IQN. The observed removal error was separate. Follow the [recovery guide](../README.md#troubleshooting) for busy logout, CHAP length and an offline disk after login; never force release. [Boot login](#windows-restart-with-probes-enabled) and [manual recovery after logout](#clean-container-restart-with-a-saved-windows-target) do not establish recovery from a broken link during writes.
- **Storage:** Limit [reclaim claims](#windows-reclaim-on-four-unraid-mappings) to the tested mappings and Mover policy. Keep [online split growth](#windows-split-disk-on-two-unraid-filesystems) experimental pending sustained Windows and Linux I/O, resource pressure and interrupted multi-file operations. A [failed boundary write](#isolated-interruption-and-recovery-trial) changed one half; do not promise atomic writes. Keep [Btrfs optimization](#btrfs-sharing-and-schedules-on-unraid) experimental pending the [overnight, standby, cache and interruption checks](#remaining-isolated-btrfs-checks).
- **Linux:** Keep [Debian loopback](#debian-kernel-initiator-test) and [Ubuntu over NAT](#ubuntu-kernel-initiator-on-unraid) distinct from a physical client or multipath. An [unavailable target](#ubuntu-boot-login-and-mounting) delayed boot despite `nofail`. Verify live link loss and power interruption only with disposable hosts and storage before making those recovery claims.

### Site-specific precautions

- Before reusing this storage, review [effective SMB access](#unraid-installation-and-live-webui-checks) to image, configuration and backup paths, including parent shares. Directory visibility did not prove file access. Test effective permissions with disposable fixtures, not real data.
- The [host reboot](#planned-unraid-host-reboot) required manual array start and Windows login. Keep array startup, Docker autostart, target publication, session login and volume availability separate in the maintenance procedure. At the next approved window, compare normalized per-field Docker fingerprints without retaining secrets. The unexplained aggregate change is not evidence of a specific configuration defect.

## Unraid and Windows observations

One disposable 1 GiB NTFS disk on a direct cache-pool mount, host networking, privileged mode off, Windows iSCSI Initiator with CHAP. Image ID `sha256:d9472c7f8bc5cc5f6d7120098a7387f6b674eb81483aca42a3d709de65c765e0`. The exact host versions, backing filesystem and Mover policy still need confirmation.

- **2026-12-13T15:47:37Z — sparse allocation and reclaim passed for this sample.** The new image allocated zero bytes. After a 512 MiB write and deletion, allocation stayed at 530.39 MiB for at least 10 seconds. Windows ReTrim released 536,870,912 bytes on the server. A retained 8 MiB file still matched its SHA-256. This smaller trial does not replace the full storage matrix in section 2.
- **2026-12-14T05:50:53Z — clean container restart passed with manual login.** Flushed an 8 MiB probe and confirmed no sessions on either side before restarting only TgtDock. The same image inode, target IQN, LUN 1 and access rules returned automatically. After manual login, the disk ID, GPT partition GUID, drive letter, capacity and SHA-256 matched. NTFS reported Healthy. Removed only the probe. This run did not test persistent Windows login or an Unraid host reboot.

### Follow-up observations

- After a Windows reboot with nonpersistent login, the portal remained but discovery returned no matching target. Refreshing that portal with `Update-IscsiTargetPortal` returned one match. Check discovery before adding a duplicate portal. A logout request also left a session active; confirm both Windows and TGT report zero sessions before restarting.
- After container restart, two `control.0` socket files remained under separate runtime directories. Only one was live in `/proc/net/unix`. Check the live socket rather than the first filesystem match. Review runtime directory cleanup separately.

### Windows reconnect field check

Unraid 7.4.1, Windows build 26300, Windows PowerShell 5.1, host networking, UID/GID 99:100, all capabilities dropped, no privileged mode. The Windows client was in regular use; only a new disposable 1 GiB RAW image on the direct cache-pool mount was formatted. This was not a destructive failure test. Docker and TGT versions, filesystem and Mover policy were not independently recorded.

- **2026-12-15T01:16:18Z — upgrade passed.** With no sessions, backed up the template, configuration and images before switching to `ahhgo326/tgtdock:0.1.0-alpha.1` (manifest `sha256:b9f03775ddc0c48f32bd488f7ca55b734ea0979b697d141da57eeaae3a25f1ad`). The original image retained its inode, size and SHA-256. Its IQN, LUN 1, address restriction and certificate survived. This was not a fresh installation.
- **2026-12-15T01:40:47Z — new disk I/O passed.** The Korean dashboard showed the new image offline at zero allocated bytes, then waiting after publication. One conditional refresh of the existing portal exposed the target. One-way CHAP login produced one nonpersistent session. The dashboard showed connected and disabled unpublishing. Verified the serial and capacity before creating GPT and NTFS without a drive letter. An 8 MiB probe matched SHA-256 after flush, close and reopen. Allocation reached 18.38 MiB; reclaim was not tested here.
- **2026-12-15T01:46:13Z — logout after dismount alone failed.** `CheckLogout` correctly refused to report release while connected. Despite successful nonforced dismounts, NTFS remounted and the session remained. Windows reported `0xEFFF0040` (device busy), MSiSCSI event 116 and Kernel-PnP event 1000, veto type 5 (outstanding open). No individual process was established as the cause.
- **2026-12-15T01:53:38Z — controlled logout passed.** Rechecked the exact session, disk and partition, verified the probe, flushed caches and dismounted without force. Taking only that disposable disk offline before logout worked. `CheckLogout` confirmed release, the Windows disk and TCP connection disappeared, and the dashboard returned to waiting.
- **2026-12-15T01:54:55Z — manual reconnect passed.** `Refresh` found the already visible target; this did not exercise its missing-target branch. CHAP restored one session, but the disk remained offline. After identity checks and explicit online restoration, the disk ID, serial, GPT partition GUID, volume GUID, capacity and probe hash matched. NTFS was healthy. No reformat or probe rewrite was needed.
- **2026-12-15T01:59:49Z — persistent registration passed.** `MSiSCSI` was already running with automatic startup. Registered only the active test session. Its persistent entry count changed from zero to one, with one connected session reporting `IsPersistent=True`. The probe still matched and the volume cache was flushed. Registration alone does not prove boot login.
- **2026-12-15T02:04:55Z — Windows boot login initially failed; delayed recovery confirmed below.** Windows restarted at 2026-12-15T02:02:29.500Z. The automatic initiator service was running, but the one matching session object reported `IsConnected=False` and zero connections. There was no established storage TCP connection and no iSCSI disk. The disk was absent, not merely offline. Volume health and probe integrity were untested. No discovery refresh, login or online change preceded these observations.
- **2026-12-15T02:07:42Z — stale server connection observed.** Early Windows discovery failed with network unreachable (`0xC000023C`) and `0xEFFF0003`. At 2026-12-15T02:03:08Z, iScsiPrt event 10 contained a Login Response with [status 03:02](https://www.rfc-editor.org/rfc/rfc7143.txt) (insufficient target resources). TGT still listed one nexus and connection for the test target. The server socket had 48 bytes queued, one unacknowledged segment, retransmissions and no ACK for 334 seconds, dating the last ACK to before Windows boot. Windows still had no TCP connection or disk. The dashboard reported connected because it checks for a nexus, not client liveness. This is consistent with the single-session guard in `docker/tgt.patch` refusing another login, not proof of which branch returned the status. The original TGT transport allocation failure can also return 03:02.
- **2026-12-15T02:18:03Z — automatic recovery after 933.5 seconds.** The old socket was still retransmitting at 2026-12-15T02:17:46Z, with 48 bytes queued and no ACK for 938 seconds. Windows reported a new TCP connection at 2026-12-15T02:18:03Z and NTFS mount event 4 at 2026-12-15T02:18:03.470Z. TGT had one connection with the matching peer port, fresh ACKs and an empty send queue. Neither the container nor the initiator was restarted during observation. No manual reconnect, discovery refresh or disk online action was needed. The exact expiry time of the previous session was not captured.
- **2026-12-15T02:18:51Z — data check passed.** One online 1 GiB disk retained its ID, serial, GPT partition GUID and volume GUID. NTFS was healthy, still without a drive letter. The original probe matched the SHA-256 below. At 2026-12-15T02:31:06Z an elevated check confirmed one connected CHAP session with `IsPersistent=True` and one matching persistent target entry. The non-elevated session query had returned `False`; do not re-register based on that flag alone.

**Recovery latency baseline (0.1.0-alpha.1):** the live target had `nop_interval=0` and `nop_count=0`. The [pinned TGT code](https://github.com/fujita/tgt/blob/f2b6215a74280b5bd97da6a766cb0538579d48c8/usr/iscsi/iscsi_tcp.c#L97-L123) skips iSCSI NOP probes at interval zero. The observed delay is consistent with unacknowledged data and the host's [`tcp_retries2`](https://docs.kernel.org/networking/ip-sysctl.html#tcp-variables) setting of 15, not a measured fixed timeout. For the [new probe policy](spec.md#unresponsive-iscsi-clients), measure old-session release, Windows login and NTFS mount separately. Do not infer a boot-time bound from the loopback result.

### Windows restart with probes enabled

- **2026-12-15T04:09:16Z — controlled release.** The persistent session was connected even though the discovery list was empty. Refreshing only the registered portal exposed the target. Verified the probe, flushed the volume, dismounted without force, offlined only the disposable disk and disconnected its session. One persistent registration remained. Both ends showed zero sessions before shutdown. TgtDock exited with code 0. Verified the configuration, template, rollback image and independent copies of both RAW files before replacement.
- **2026-12-15T04:11:16Z — private test build started.** Unraid 7.4.1, Docker Engine 29.8.2, direct Btrfs cache mount, host network, UID:GID 99:100, all capabilities dropped, no new privileges. The local runtime `tgtdock:nop-20261215-0252` (image ID `sha256:a45c8802055536c3403bab1b4271ab9dfc1b318df8d983bca9ca700de39df2b1`) used the tested server and TGT binaries. Both restored targets had LUN 1, `nop_interval=10`, `nop_count=3` and `MaxConnections=1`. Before login, the RAW inodes, sizes, ownership, modes and hashes, database, certificate and key matched the pre-upgrade checks. HTTPS returned 200 and container autostart remained enabled. The user template references the local image, not a registry release.
- **2026-12-15T04:43:04Z — manual reconnect and online recovery passed.** The new TCP connection began at 2026-12-15T04:42:52Z. No new registration was requested. Elevated checks found `IsPersistent=True` and one saved target. The returning test disk was offline. Verified its identity before bringing it online; the partition and volume GUIDs, healthy NTFS without a drive letter and original probe hash matched. At 2026-12-15T04:44:28Z the same TCP socket was still present with empty queues. Only the test target had a session. The pre-test Windows boot time was 2026-12-15T02:02:29.500Z. This was neither an automatic reconnect nor the separate clean container restart test.
- **2026-12-15T06:01:07.500Z — Windows restarted with the test disk connected.** The server logged one TCP connection timeout after three unanswered NOPs at 2026-12-15T06:01:22Z. The line did not identify a target or timestamp the last good reply. The interval from Windows boot to that log is not the probe timeout. At 2026-12-15T06:01:31.535Z the initiator still reported a network-unreachable login failure and failed discovery. No iScsiPrt event 10 was observed on this boot.
- **2026-12-15T06:01:41Z — automatic reconnect passed.** The new TCP connection appeared 33.5 seconds after boot, down from 933.5 seconds (900 seconds, 96.4% less in this comparison). NTFS Operational event 4 recorded the matching mount at 2026-12-15T06:01:41.3853826Z, 33.885 seconds after boot. No portal refresh, manual login, online action or service restart was needed. This single reboot does not establish a worst-case recovery time.
- **2026-12-15T06:04:18Z — integrity passed.** The 1 GiB disk returned online with the same ID, serial, GPT partition GUID, volume GUID, healthy NTFS, no drive letter and the original 8 MiB SHA-256. At 2026-12-15T06:04:53Z an elevated check confirmed one persistent CHAP session and one saved entry. At 2026-12-15T06:06:11Z Unraid showed one session on the test target only, the matching TCP peer port, empty queues and unchanged 10/3 settings. The container had not restarted.
- **2026-12-15T09:25:20Z — follow-up observation after another boot.** When validation resumed, Windows reported a boot at 2026-12-15T09:07:02.500Z, a matching TCP connection at 2026-12-15T09:07:40Z (+37.5 s) and NTFS event 4 at 2026-12-15T09:07:40.4258168Z (+37.926 s). One persistent session and one saved entry matched. The original disk and partition identities, healthy volume and probe hash were intact. The intervening restart was not supervised; this is not another controlled automatic recovery trial.

**Windows restart acceptance:** first compare the OS boot time with the pre-test value. Before any portal refresh, manual login or online change, check for one matching persistent session, one disk and the matching connected target on the server. Record automatic login separately from disk online state and volume availability. Compare the saved identities, 1 GiB capacity, NTFS health and the original 8 MiB probe (`SHA-256 63fec4c99b287e7ecacd144dd6df4262441455f4fe49ee385cacc09653238981`). No drive letter is expected. An offline disk is not a successful automatic volume recovery. Stop on mismatches; never initialize a returning disk.

**Improvement notes:** explain the letters-and-digits-only CHAP rule before submission. Distinguish a busy Windows volume from a server logout failure. Document the verified offline/online sequence as an explicit, identity-checked option, not an automatic change. Keep `CheckLogout` observational. A connected session alone cannot establish that a Windows disk is online.

### Clean container restart with a saved Windows target

This was a planned maintenance test on the same private build and mounts, not an active-session interruption or a Windows reboot.

- **2026-12-15T06:10:08Z — controlled logout.** The session was live but the portal discovery list needed a refresh. Verified the original probe, flushed the volume, dismounted without force and offlined only the test disk. Explicit logout left one matching persistent registration. Both sides reported zero sessions and no established iSCSI connection before shutdown.
- **2026-12-15T06:11:03.607Z — automatic publication passed.** TgtDock exited with code 0 at 2026-12-15T06:11:02.939Z. The same container started at 2026-12-15T06:11:03.089Z. Both targets were ready and HTTPS returned 200 by the check above. The TGT report matched apart from the test target's session revision resetting from 2 to 0. Both IQNs, LUN 1 mappings, serials, CHAP account bindings, IP and initiator ACLs, NOP 10/3 and single-connection settings were intact. The RAW hashes, inodes, sizes, ownership and modes matched, as did the database, TLS files, container configuration and mounts. There was one live control socket. Privileged mode remained off.
- **2026-12-15T06:12:42Z — registration preserved, no automatic login observed.** Windows had one saved entry but no active test session about 98 seconds after the server readiness check. The initiator service stayed running. This was an explicit logout, not a test of retrying a dropped live connection.
- **2026-12-15T06:12:49Z — manual recovery passed.** Manual CHAP login at 2026-12-15T06:12:47Z required neither a new target nor another registration. The session reported `IsPersistent=True`. The disk retained its offline state; after verifying its identity, brought it online and confirmed one saved entry. At 2026-12-15T06:13:22Z the server showed one matching connection on the test target only. At 2026-12-15T06:13:24Z Windows again showed one 1 GiB disk with the original ID, serial, GPT partition GUID, volume GUID, healthy NTFS without a drive letter and the original 8 MiB probe hash.

### Planned Unraid host reboot

**2026-12-15T12:55:24.232Z — normal reboot requested in Unraid Main.** Unraid 7.4.1, Docker 29.8.2, the [private NOP build](#windows-restart-with-probes-enabled) without the [local portal fix](#portal-collision-regression), one XFS data disk, one direct Btrfs cache pool and two unassigned parity slots. Array auto-start was **off**; Docker and TgtDock auto-start were **on**. No settings were changed. This was planned maintenance, not a live-session outage.

- **Before reboot:** No parity operation, Mover, active VM or SMB write handle was observed. The backup directory contained both 1 GiB copies and the rollback image was present. Checked the original Windows disk, partition, NTFS and 8 MiB probe, flushed, dismounted without force, offlined only that disk and logged out. At 2026-12-15T12:54:06Z one persistent registration remained. Both sides had zero sessions and no established iSCSI connection. Captured file and configuration fingerprints before reboot.
- **Host and array:** The web interface became unreachable and responded again at 2026-12-15T12:59:41Z. The boot ID changed; the new host boot time was 2026-12-15T12:57:52Z. After operator sign-in the array was stopped as configured; neither application port was listening. Physical device and slot fingerprints matched, with no missing, wrong, new or replaced disks. The WebGUI reported a valid configuration. Requested a normal array start at 2026-12-15T13:12:14.185Z. The wait for sign-in and manual array start is not a service startup measurement. No unclean-shutdown message was found in the checked current boot log.
- **Server recovery:** Without a manual Docker start, the same TgtDock container started at 2026-12-15T13:12:59.724Z. Both ports were listening by 2026-12-15T13:13:00Z. The original five running container IDs returned; individual unrelated applications were not tested. Both targets were published with zero sessions. The TGT export report excluding session revisions, NOP 10/3, `MaxConnections=1`, address-specific listeners, TLS fingerprint and HTTPS 200 matched. SQLite integrity was `ok`. The database and disk records, TLS files, template, storage identity, both RAW SHA-256 hashes, inodes, sizes, allocated blocks, ownership and modes matched **before** Windows reconnected.
- **Docker comparison limit:** The combined digest of `docker inspect` fields `.Config`, `.HostConfig` and `.Mounts` changed. Reversing the mount order alone did not reproduce the earlier digest. Only the aggregate was retained, so the differing field is unknown. The image ID, manager and daemon binaries, both writable bind paths, `99:100`, host networking, non-privileged mode, dropped capabilities, no-new-privileges, 60-second stop timeout, addresses, ports and autostart list checked out. Do not claim an identical full Docker configuration. Compare normalized per-field fingerprints without logging secrets during a future maintenance window.
- **Windows recovery:** At 2026-12-15T13:14:33Z there was still one saved entry but no session after the earlier explicit logout. A first manual attempt was rejected locally (`ISDSC_INVALID_CHAP_SECRET`, iScsiPrt event 35: below the 12-byte minimum). A fresh secure prompt validated the format. At 2026-12-15T13:25:10Z manual CHAP login succeeded without changing credentials or creating a new registration. The disk was still offline. Verified its identity before bringing it online. At 2026-12-15T13:25:32Z the original disk ID, GPT partition GUID, volume GUID, healthy NTFS and 8 MiB SHA-256 matched, with one persistent session and one registration. At 2026-12-15T13:26:49Z the server confirmed the matching TCP peer on the test target only, HTTPS 200 and no container restart loop.

**Result:** Automatic publication after manual array start and manual Windows recovery passed. This does not demonstrate unattended host-to-volume recovery, automatic Windows retry after an unexpected outage, or a restore from backup.

### Windows reclaim on four Unraid mappings

**2026-12-15T10:37:15Z to 2026-12-15T10:54:03Z — passed for these four paths.** Unraid 7.4.1, Docker Engine 29.8.2, TGT 1.0.99 and Windows build 26300. A temporary instance used the [private image and runtime restrictions](#windows-restart-with-probes-enabled) above: host network, separate ports, UID:GID 99:100, no privileged mode, all capabilities dropped and no new privileges. This was a live LAN and the existing PC, not a clean client or isolated network. Only disposable disks used the temporary portal, one at a time, with a single-client ACL and nonpersistent CHAP login.

- **Sparse creation — passed.** Each 8 GiB RAW started at zero allocated bytes. TgtDock reported sparse and reclaim support on all four mounts. Measured host file allocation as `stat` blocks times block unit, not free space on the share. Each pair of mappings shared one filesystem. The pool-only share had no secondary location; the general user share was array-only. Mover was idle at checks. The direct paths bypassed the share layer. Verified the share files on their physical backing paths; no relocation or multi-disk allocation was tested.
- **Host hole punching — passed at 2026-12-15T10:37:37Z.** On each path, punching the middle 8 MiB of a separate 16 MiB random file kept its length, returned zeros in the hole, preserved both 4 MiB edge hashes and reduced allocation from 16 to 8 MiB. No image was punched directly.
- **Windows reclaim — passed.** Confirmed thin provisioning on each exported LUN 1, matched the target, serial and new blank disk before GPT initialization and quick NTFS format, and checked disk, partition and volume identities before I/O. No drive letter was assigned. Kept an 8 MiB random file, then wrote, flushed and verified a separate 1 GiB random payload. Deleted only that payload. Sampled 10 seconds after deletion and again 10 seconds after `Optimize-Volume -InputObject $verifiedVolume -ReTrim`. The expected outcome was smaller allocation than after the write, unchanged virtual size and an intact retained file.

Host allocation in bytes. The baseline includes the retained file. Timestamps are the last ReTrim samples.

| Mapping | After NTFS | Baseline | After write | After delete | After ReTrim | UTC |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| Direct Btrfs pool | 26,796,032 | 35,188,736 | 1,108,930,560 | 35,188,736 | 35,188,736 | 2026-12-15T10:43:26.404Z |
| Pool-only share (shfs → Btrfs) | 26,796,032 | 35,188,736 | 1,108,930,560 | 35,188,736 | 35,188,736 | 2026-12-15T10:45:39.034Z |
| General user share (shfs → XFS) | 26,800,128 | 35,192,832 | 1,108,934,656 | 35,192,832 | 35,192,832 | 2026-12-15T10:46:34.767Z |
| Direct XFS array disk | 26,800,128 | 35,192,832 | 1,108,934,656 | 35,192,832 | 35,192,832 | 2026-12-15T10:47:29.792Z |

All four files had already released **1,073,741,824 bytes before manual ReTrim**. ReTrim succeeded but released zero additional bytes, unlike the [earlier 512 MiB trial](#unraid-and-windows-observations). Each RAW retained its inode and 8 GiB length, the retained SHA-256 matched and the final allocation held after normal logout. This measures backing-file allocation, not device discard, snapshot retention or a captured SCSI command trace.

**Portal handling and cleanup.** Two discovery portals used the same host on different ports. An object-based refresh initially left the previous target visible instead of the new one. Stopped before login, verified the new target with an address-and-port refresh and replaced only the unused zero-allocation test image. Later refreshes specified both fields. After logout, `Remove-IscsiTargetPortal` returned `0x80041005` and both portals were still present. `iscsicli RemoveTargetPortal <host> <temporary-port>` removed only the temporary entry. Confirm portal and session identities independently rather than relying on a portal address alone.

All test sessions were gone on both sides before shutdown. Removed the test disks through the API, stopped the temporary instance at 2026-12-15T10:53:06Z (exit 0) and removed its container, configuration and private test directories. No share settings changed. The original container start time and TCP connection were unchanged. At 2026-12-15T10:54:03Z the original persistent session, disk identity, GPT partition, healthy NTFS volume and 8 MiB SHA-256 matched.

## Recovery regression checks

**2026-12-14T06:44:12Z — integrated local checks passed.** This section supersedes the earlier observations for the new build only. No Unraid installation or Windows session was changed.

| Scenario | Result |
| --- | --- |
| Interrupted create and expansion | Both completed files returned offline with the recorded identity and exact size. Only an explicit publish exported them. The previous end-of-disk marker survived. An original-length growth stayed at its old size. Missing or wrong inode and unexpected length stayed in review; publish and delete were refused. |
| Read-only mappings | Both `primary-ro` and `extra-ro` isolated the affected disk while the dashboard and writable target remained available. Writes on the unaffected disk survived restoration. All nine volume cases passed, including the three expected refusals. No test volumes or containers remained. |
| Control socket | Normal shutdown removed the endpoint. Crash restarts reused the private path. An active listener, symlink and ordinary file were all preserved and startup refused. No cleanup of legacy random paths was attempted. |
| Lost client and interrupted I/O | Client exit released the session. The service was killed after 3,358,720 bytes of new allocation during a 32 MiB request. On restart the original QEMU request completed within the observation window and all 32 MiB matched. Retained patterns and new I/O passed. This single outcome does not establish atomicity, Windows retry timing or power-loss safety. |
| Windows support and UI | Mock cmdlets passed on Windows PowerShell and PowerShell Core. A browser with sample data verified read-only and interrupted-operation messages, both helper commands and a 390 px drawer. See the [Windows field check](#windows-reconnect-field-check) for live discovery and logout results. |

Rust formatting, six unit tests, Clippy with warnings denied, the engine and 96 MiB API checks, TypeScript/Vite build and local runtime image build passed. The historical failures below describe the pre-change builds.

- **2026-12-15T14:19:05Z — Windows portal regression passed with mocks.** The local CIM class keyed portals on the address alone. With two ports on one IP, the old object-only call failed the new test. Windows PowerShell 5.1 and PowerShell 7 passed with explicit address and port on both 3260 and 13260, an unrelated IQN, no refresh on a hit and rejection of an ambiguous registration. The query still uses `Get-IscsiTarget -IscsiTargetPortal` and filters by exact IQN. No real registration was changed. Both languages now explain the CHAP length at login, busy logout and offline disks; 11 Node tests and the Node 24 web build passed.
- Run `windows/test.ps1` in PowerShell with mocked cmdlets only. It verifies portal scoping, one conditional refresh, delayed logout, lingering sessions and disk handles, ambiguous configuration and query failures. See [Microsoft's portal refresh](https://learn.microsoft.com/en-us/powershell/module/iscsi/update-iscsitargetportal) and [session query](https://learn.microsoft.com/en-us/powershell/module/iscsi/get-iscsisession). Real PC login and logout remain separate field checks.
- The API test now requires a single fixed control socket during operation and no socket after a clean stop. Check both abrupt and normal restarts. Completed matched create/grow operations must recover offline without an export. A growth interrupted before resize retains its original size. Missing or inconsistent evidence must remain in review with publication and deletion blocked.
- Keep the original QEMU writer alive across restart. Observe it for up to 15 seconds without issuing a second write. A success requires a complete pattern match; record error or pending results as unconfirmed. Always check previously flushed data separately.
- The mount matrix now requires both read-only data mount cases to isolate only the affected target. Verify new writes on the other disk after remounting both writable. Missing primary and absent or malformed configuration remain startup refusals.

### Isolated interruption and recovery trial

**2026-12-15T12:07:08Z to 2026-12-15T12:12:38Z.** Docker Desktop Linux 29.8.2, local `reconnect-api-test` image ID `sha256:b0aa68f57ff4472afc9f5b996196ad24eec03743a369f581ac37c690e5bc60bd`. The manager and TGT hashes matched the private Unraid build. Each case used a new container with only loopback, UID:GID 99:100, no capabilities, no new privileges, a read-only root and private tmpfs (48 MiB config, 96 MiB primary and 88 MiB secondary when used). The fault fixtures used the [loopback helpers](../docker/test_support.py), not production data, mounts or sessions.

- **Publish and unpublish — passed.** Delayed the final SQLite update with a disposable trigger, observed the intended TGT change while the database still said `publishing` or `unpublishing`, then killed the isolated service group. Removed the trigger before restart. After each interruption the affected disk returned in `review` without automatic export. After confirming the image identity and absence of a session, explicit unpublish returned the disk offline. One new publication restored the original identity and test pattern. Whole-image SHA-256 matched. An unrelated export returned exactly once and retained its own data.
- **Interrupted deletion — contained, not automatically recoverable.** Killed the service after the confirmed RAW unlink but before the final database delete. The record stayed `deleting` / `unavailable`; no replacement or export appeared. Separately modeled a committed delete intent before unlink: the original file remained intact in `review`. Both refused publish, unpublish and repeat deletion. A simulated split deletion with one part absent also preserved the surviving part without recreating the other. SQLite integrity passed. These checks prove containment, not restoration of removed data or an end-user repair procedure.
- **Live directory substitution — passed for this fixture.** While a QEMU RAW session was active, moved the disposable secondary data directory aside, then supplied a different marker and a same-length file. The dashboard marked the disk unavailable. New creation on that location, unpublishing the active target and deletion were refused. A write reached only the original open inode; the substitute's hash did not change. The primary target stayed usable. After clean logout, original directory restoration and restart, both targets and the retained and new data matched. This was not a kernel mount swap. An unavailable path does not imply an existing session has stopped writing.
- **One full split member — error surfaced; writes are not atomic.** Filled only the 88 MiB secondary tmpfs while more than 64 MiB remained on the primary. The API reported zero free bytes there and rejected creation even with overcommit. A 128 KiB write straddling the 1 GiB part boundary failed. The first 65,536 bytes had changed; the last 65,536 had not. Both unrelated flushed markers survived. Checked each half before releasing the filler and writing a distinct replacement pattern. Full readback and markers passed after restart.
- **Active-session daemon loss — passed for QEMU.** Killed only the private TGT child with a client connected. The dashboard reported `ready=false` and `unknown`; scan, unpublish and delete failed closed. The flushed image hash matched. After restarting the manager the original QEMU process verified its read. A fresh initiator also verified the retained pattern, a new write, flush and readback. This does not prove recovery from Windows link loss or power failure.

### Live mount change and cold restore

**2026-12-15T14:14:33Z to 2026-12-15T14:15:09Z — passed.** Debian WSL2, kernel `5.15.167.4-microsoft-standard-WSL2`, btrfs-progs 6.14, Dockerfile `api-test` image ID `sha256:c9d641f69bcfa463d611826bd00173db0bf2736b07baa134489e7d7234fe63a0`. Used its verified binaries in a read-only root, private PID, mount and loopback network namespaces, 192 MiB tmpfs configuration, and fresh 512 and 768 MiB Btrfs loop filesystems. Only the external fixture controller could change mounts. TgtDock ran as 99:100 with no effective capabilities and no new privileges. These were supervised fixtures, not changes to the operating server.

- **Kernel mount change:** With a QEMU session open, moved the secondary mount away, exposing an empty writable directory on the primary device. New creation failed; a flushed write reached the original open inode and the parent stayed empty. Moved a third 512 MiB Btrfs mount into place. It was empty, then given a different marker and a same-name, same-length RAW. The disk remained unavailable; creation, active unpublish and deletion failed. Another flushed write reached the original inode only. The substitute's SHA-256 stayed unchanged, and an unrelated primary target accepted I/O. After logout and restart with the substitute, only the primary returned. Stopped the service, restored the original mount and restarted: both exact targets appeared once and all five markers matched. **Unavailable does not mean that an existing writer has stopped.** This was not physical device loss or a concurrent mount race against a management operation.
- **Deletion and recovery:** Started with one published control disk and three offline disks. After a clean stop, unmounted both filesystems, checked loop detachment, and made independent, hash-verified whole-filesystem copies plus a private copy of the configuration. On the disposable working set only, modeled committed deletion intents with an intact RAW, an unlinked RAW and one of two split parts missing. Restart produced `review`, `unavailable`, `unavailable` respectively. Only the control was exported. All nine publish/unpublish/delete attempts failed, remaining hashes matched and missing files stayed absent. This supplements the [actual interruption after unlink](#isolated-interruption-and-recovery-trial); these three cut points were modeled, not three power cuts.
- **Restore:** Stopped again with no client connected. Kept the damaged set separate, detached both originals, and mounted independently verified copies of the backup with a fresh configuration mount. Both storage markers, SQLite and TLS hashes, and all five file inodes, lengths and whole-file SHA-256 values matched the recovery point before startup. Only the control returned automatically. Explicit publication of the other three restored four exact, distinct targets, authenticated reads and all five markers. A new split write and flush survived another restart. SQLite integrity passed. No active fixture mounts or loop devices remained.

**Operator procedure:** Stop client writes, disconnect cleanly and verify both ends before stopping TgtDock. Preserve the entire failed set, including any surviving parts. Do not retry deletion, modify SQLite, manufacture missing files or mix backup generations. Choose a verified pre-deletion point for **all** mappings and configuration; account for newer writes on unrelated disks before rolling anything back. Restore into isolation with the old devices detached, preserving ownership, permissions, markers and inodes. Do not expose clones with duplicate filesystem IDs or target IQNs alongside originals. Compare identities, sizes and hashes before startup; check intended exports, LUNs, authenticated reads and filesystem/application consistency before enabling writes. If a consistent point is unavailable or identity differs, keep the originals offline for specialist recovery. A file copy with new inodes is not a demonstrated restore path.

### Portal collision regression

**Before the fix.** A busy management port caused startup refusal without a fallback. With the requested IPv4 iSCSI port occupied, upstream `iscsi_tcp_init` ignored portal registration failure and opened default listeners if the portal list was empty. The manager detected the mismatch before export restoration. With the manager nested under a test harness, the empty daemon survived for at least five seconds. At 2026-12-15T12:11:37Z the actual runtime entrypoint as PID 1, sharing only an isolated loopback namespace with a custom-port holder, briefly opened both IPv4 and IPv6 wildcard listeners on 3260 before exiting with code 1. The listeners disappeared on container exit. The direct daemon regression timed out on the old binary. No external connectivity or client access was tested.

**2026-12-15T12:17:57Z to 2026-12-15T12:19:27Z — local fix passed.** The [TGT patch](../docker/tgt.patch) rejects missing, failed or empty portal registration instead of attempting a wildcard bind. The manager's independent exact-portal check remains. The normal network-disabled build could not fetch Debian packages. Built untagged local test images offline using the installed Debian 12 toolchain, the verified pinned archive, the Dockerfile's patch and make steps and existing engine/API/runtime layers. All eight upstream files patched without fuzz. The three images had the same new `tgtd` SHA-256 `d8a4dad9c43eb26601a2e1a2bd0b3b27ec8fbf642dbee02473f5733f0493d044`; the manager was unchanged. This was not a clean release build or an Unraid deployment.

- The [API suite](../docker/api-test.py) now starts `tgtd` directly with an occupied custom port, a missing portal among other options and no arguments. All three refused startup. A separate PID 1 collision check saw exit 1 and no wildcard listeners while sampling both TCP families. With the default port busy under the nested harness, no daemon remained after five seconds. Releasing the port restored the original image and readback. A successful custom-port start exposed only the two configured loopback endpoints and exited cleanly.
- Engine and full API suites passed without skips. The silent session cleared in 39.7 seconds. After killing the service during a 32 MiB write, the original client completed after restart and verified every byte. The separate 96 MiB capacity case, interrupted create and growth, crash recovery and control-socket guards passed. The interrupted-write result is not an atomicity guarantee.

### Dockerfile baseline and regressions

**2026-12-15 UTC — local baseline, not the final pair.** Built `engine-test`, `api-test`, `runtime` and `sources` from the normal Dockerfile for `linux/amd64` on Docker Desktop. Runtime image ID `sha256:161306c6afa0f6e401bdeaff0d4139a5b17df17a95800432697511814232c968` and source image ID `sha256:04f860abe0a1be2f0cd02cf44f0387039f5681f1a775bd6bfc790efc408166ae` passed [the pair comparison](../.github/scripts/verify-images.sh). These are local image IDs, not published digests. Both 3260 and 13260 conflict runs refused startup without observed wildcard listeners in either TCP family. Normal custom binding and shutdown passed. The engine, API and nine mapping cases passed; silent-session expiry took 39.9 seconds. The interrupted 32 MiB I/O check verified the data after restart, not write atomicity.

Rust 1.91.1 formatting, 17 tests and Clippy with warnings denied passed. The ignored Btrfs ioctl test passed separately on disposable Btrfs, as did the Btrfs integration suite. Template defaults, PowerShell mocks and Node 24 tests/build passed. The later web copy and Windows helper have [separate regression results](#recovery-regression-checks).

**Split fixture correction, 2026-12-15T14:02:38Z.** Renaming and restoring a part changes its ctime, invalidating its cached fingerprint. The old mixed test sometimes counted 131,072 matched bytes instead of 65,536. Isolated probes showed the restored part alone matched 65,536 bytes for repeated data and zero for unique data. Rescanning first left exactly 65,536 bytes scanned and matched for the new RAW in both cases. Strengthened [the assertion](../docker/split-test.py) without changing the optimizer. The full split test then passed, including connected growth, both restart paths and deletion.

This baseline predates the split fixture and WebUI changes.

### Local candidate pair

**2026-12-16T04:16:08Z — current local pair, Docker guidance and security option.** Built `linux/amd64` runtime `sha256:a8287465c9035148c46faab07302e8bf5b6c04997cebf4218a990e16abe30fe2` and sources `sha256:abec6cd8406cde22c6dd1891ab700e125e5bab14048b2e830edb67b00a67a2ce` on Docker Desktop Engine 29.8.2. These are local image IDs, not registry digests. [Pair verification](../.github/scripts/verify-images.sh) passed. The source image matched `web/src` byte for byte. The built dashboard included the revised English and Korean setup and NAT hints without host-specific instructions. All 297 compared hashes (manager, startup script, TGT binaries and packaged documentation) matched the Debian trial runtime.

- **Regression.** The new localization test failed on the previous wording. Node 24.19.0 passed all 13 tests (8 localization and 5 guidance/initiator), clean npm installation and production build. Debian WSL with Rust 1.91.1 passed formatting, locked tests (18 passed, one dedicated Btrfs test ignored) and Clippy with warnings denied. Windows PowerShell 5.1 and PowerShell 7.7.1 passed the mocked helper suite. The CI template assertions passed locally.
- **Containers.** The isolated TGT engine smoke test exited 0 and reported a 1 GiB LUN with 512-byte blocks. API checks passed (10 passes, no skips). The runtime refused occupied ports 3260 and 13260 without an observed wildcard listener. Custom listeners and clean shutdown passed.
- **Security option.** The eight installation command blocks matched across languages and passed Bash syntax checks. Compose 5.6.0 rendered the required addresses, host network, bind guards and setup code lifecycle. Both launch methods accepted `no-new-privileges=true` without a CLI deprecation warning. With isolated names, loopback, `network=none` and disposable tmpfs instead of persistent mounts, `/proc` showed `NoNewPrivs: 1` and zero effective capabilities for **both** `tgtdock` and `tgtd`. Both containers exited 0 and were removed. No new VM, browser, hosted CI or publication run is implied.

**2026-12-16T00:23:03Z — Debian trial pair, Linux guidance only.** Runtime `sha256:089af0314886394d76b23117be5b3b8592a562b5707a52df5caff289a2e41ce4` and sources `sha256:32ba56e867a1f68e9176d81bb1be68c25ee5ebdadd3ddb592441d77e97d2628e` are local IDs. The regression detected the previous live-growth wording. All 12 Node 24 tests, clean npm install, production build and [pair verification](../.github/scripts/verify-images.sh) passed. Both locale files matched the source image byte for byte. The runtime bundle contained the new warnings in both languages. The manager, startup script, both TGT binaries and packaged notices matched the preceding GUI candidate by SHA-256. Retained that build's server and listener results; this pair was not installed on Unraid.

**2026-12-15T23:06:21Z — GUI trial pair passed verification.** After adding the TLS fingerprint and Settings guidance, the local `linux/amd64` runtime index was `sha256:0528071e3c34b0d3bd4f5fabba8e7bc879f8c194de9450c959ec4e62aa9b615b` and the sources image was `sha256:5eb1a1b0171e72619b2fd83004d979d71f4da490dc8e95e1e27ff5703b2c7d7d`. These are not public registry digests. The [pair check](../.github/scripts/verify-images.sh), license comparison, API regression (10 passes, no skips), both port conflicts and the normal listener check passed. The TGT inputs and binaries matched the previously rebuilt pair below; this was not a second offline rebuild. Rust formatting, tests (18 passed, one dedicated Btrfs test ignored) and Clippy passed. Node 24 tests (12) and production build passed after `npm ci` used the registry to supply missing cache entries.

**2026-12-15T21:35:57Z — passed locally.** Built the updated working tree with the normal `linux/amd64` Dockerfile on Docker Desktop (Engine 29.8.2). Runtime `sha256:9d14266f0c21040584887c04b54ad559397f893b2d2c63c64279783534a869e1` and sources `sha256:24b40b36580870e4c5c5c9a13b19a72446b6f4cf22f88adf39a51012d882c703` are local image IDs, not registry digests. [Pair verification](../.github/scripts/verify-images.sh) passed. The runtime archive hash, Dockerfile, patch, three headers, notice collector and licenses matched. The four dashboard licenses matched the installed packages from the same npm lockfile. The [offline rebuild](#runtime-source-and-notices) used the stopped runtime's documentation tree, an empty build directory and no network. All eight patched files retained dated notices. Both TGT binaries matched the runtime byte for byte.

On isolated loopback, occupying 3260 or 13260 caused startup to fail. No wildcard listener was observed during sampling and only the test holder remained. Normal custom binding and shutdown passed. No registry publication, tagged release or hosted CI run is implied.

## Linux client preview checks

- Check both languages before and after login. Only the Linux guide should show separate boot login and mount sections. Verify the copy action preserves the selected IQN, non-default port and default interface. Only `node.startup` may be updated. The mount example must not be a runnable command.
- On a disposable client, check boot login and mounting separately. Verify the filesystem UUID and type against LUN 1, validate the edited fstab with `findmnt --verify`, then reboot. Compare `iscsiadm -m session` and `findmnt --mountpoint <path> -o TARGET,UUID` before writing. Repeat with the target unavailable: boot should continue with `nofail`. Do not write to an unmounted path.

**2026-12-14T07:46:39Z — preview checks passed; kernel initiator not verified.** Debian 13 on WSL 2.4.11.0 ran kernel `5.15.167.4-microsoft-standard-WSL2`. Its running `/proc/config.gz` explicitly disabled `CONFIG_SCSI_ISCSI_ATTRS` and `CONFIG_ISCSI_TCP`; the TCP transport was absent and `open-iscsi` was not installed. Installing userspace tools alone would not provide a block device. No WSL kernel, client settings or Unraid data were changed.

- WSL: Rust formatting, seven unit tests, Clippy and `sh -n` on the generated command snippets passed. Syntax checking did not execute the commands.
- Docker Desktop Linux (Engine 29.8.2): the [API test](#local-api-test) used a disposable 1 GiB LUN on a 96 MiB tmpfs. The TGT target accepted a Debian-style IQN with multiple colons. Discovery showed the target to the matching initiator and hid it from a different IQN at the same address. CHAP rejected the wrong secret. Two separate libiscsi requests read the same LUN 1 capacity, returning to the published state after each. The runtime image built. These checks use the Linux userspace client, **not** `iscsiadm` or kernel filesystem I/O.
- Node 24.19.0 in `web/`: `node --test test/initiator.test.mjs test/guidance.test.mjs test/i18n.test.mjs` (seven tests), `npm run build`, and template XML parsing passed. Browser fixtures covered input rejection, guide switching, creation to publication, isolation of Windows and Linux commands, a non-default port, 390 px layout, Korean and English, and session transitions with unpublish blocked while connected. No command was run on a remote client.

**Follow-up:** the [Debian kernel test](#debian-kernel-initiator-test) below supersedes the earlier userspace-only limitation for that VM. A separate [Ubuntu VM connected to Unraid](#ubuntu-kernel-initiator-on-unraid) over a non-default port. Both tests are specific to their setups; keep Linux in preview.

References: [Open-iSCSI administration](https://github.com/open-iscsi/open-iscsi), [Debian iscsiadm(8)](https://manpages.debian.org/trixie/open-iscsi/iscsiadm.8.en.html), [Ubuntu initiator](https://documentation.ubuntu.com/server/how-to/storage/iscsi-initiator-or-client/), [WSL kernel settings](https://learn.microsoft.com/en-us/windows/wsl/wsl-config).

## Debian kernel initiator test

**2026-12-14T08:11:44Z — passed in 218 seconds from a fresh VM, including teardown.** Windows 11 Pro, VirtualBox 7.2.8 using the Windows hypervisor, Docker Desktop Linux Engine 29.8.2, Python 3.12.9. Guest: Debian 13.8, kernel `6.12.121+deb13-amd64`, Open-iSCSI `2.1.11-1+deb13u2`, Docker Engine and CLI `26.1.5+dfsg1-9+deb13u1+b1`, e2fsprogs 1.47.2. The target and kernel initiator shared guest loopback (`127.0.0.1:3260`), not the Unraid or Windows storage network.

### Reproduce on Windows

Use Python 3.11 or later, VirtualBox 7.2 in the default installation directory, Windows OpenSSH, curl, bsdtar with ISO9660 output and Docker Desktop's `desktop-linux` context. Allow outbound HTTPS and guest package downloads, 2 vCPUs, 2 GiB RAM and temporary disk space for a 3 GiB raw boot image, 12 GiB dynamically allocated VDI, archive and container export. Run at the repository root:

```powershell
# Build first when the tag is missing or the project has changed.
docker --context desktop-linux build --target runtime -t tgtdock:linux-local .
python tests/linux-vm/run.py
```

The runner checks a pinned SHA-512 from the [Debian cloud build](https://cloud.debian.org/images/cloud/trixie/20261209-2687/SHA512SUMS), seeds a unique guest with [NoCloud](https://docs.cloud-init.io/en/latest/reference/datasources/nocloud.html), forwards SSH to Windows loopback only and compares guest image layers with the local export. Do not use an untrusted image. Debian's `docker-cli` is separate from `docker.io` when installing without recommendations. No host drive, Docker socket, privileged container or shared folder is required. Do not run `guest.py` directly. It partitions, formats and resizes a disposable test LUN inside this VM.

The host checks the VM UUID, name and configuration path before unregistering. Only the temporary workspace is removed. If the host process is forcibly interrupted, verify the printed VM name and workspace before manual cleanup; never reuse a partially tested disk. On Windows a transient sharing violation on `VBoxHardening.log` can outlive VM unregistration. The runner retries that specific error for up to 15 seconds. The integrated run left the prior VM list unchanged, no matching media registrations and no temporary workspace or SSH key.

### Observations

- Setup, clearing the enrollment code, and authenticated management worked. SendTargets on the default interface returned only the expected IQN and portal group 1. Two extra targets, one with the wrong initiator IQN and one with the wrong IPv4 ACL, were hidden. The node record was root-owned, mode `0600`, under `/var/lib/iscsi/nodes`. Incorrect CHAP failed with exit 24. Correct login exposed LUN 1, and the API refused unpublish, growth and deletion while connected.
- The guest checked cloud instance and VirtualBox hardware identity, the single session, by-path link, SCSI transport, serial, LUN, image and device sizes, mounts and existing signatures. Plain `blkid -p` reported parent GPT entry metadata on the new blank partition. `blkid -p -D` excludes those details; the test also checks `wipefs` and compares the entire partition with zeros before formatting. A separate check rejected GPT and ext4 signatures and accepted a blank sample.
- The initial 1 GiB sparse image occupied zero data blocks. After creating GPT and ext4, writing an 8 MiB probe, syncing and trimming, the backing image occupied 42,864,640 bytes. Writing and syncing 256 MiB raised allocation to 311,300,096 bytes. Deletion alone left it unchanged. `fstrim` returned allocation to 42,864,640 bytes: exactly 268,435,456 bytes reclaimed, measured on the backing file, not inferred from the command output.
- A clean unmount and targeted logout preceded container restart. Manual reconnection preserved the probe SHA-256. Offline growth from 1 to 2 GiB, GPT relocation, partition extension and ext4 resize preserved the target, serial, partition and filesystem UUIDs and probe hash.
- After clean logout, only the test node was marked automatic. A changed guest boot ID, successful `open-iscsi.service` login and connected API state confirmed automatic reconnection without a test-issued login. The test mounted the filesystem manually and rechecked identity and hash. Final unmount, logout, unpublish and container stop succeeded.
- This is not evidence for automatic mounting, remote network failure recovery, abrupt power loss, multipath, Ubuntu, a non-default port, physical SSD discard or Linux-to-Unraid operation. No Unraid restart was involved.

## Ubuntu kernel initiator on Unraid

**2026-12-15T12:38:25Z — remote trial.** Windows 11 Pro, VirtualBox 7.2.8, 2 vCPUs and 2 GiB RAM. The disposable guest used the [Ubuntu Noble cloud image](https://cloud-images.ubuntu.com/noble/current/) (`noble-server-cloudimg-amd64.vmdk`, SHA-256 `b96aab91c1eb75bb7f3bb74879190a2e22d19bac10623049c86ada6788927cd5`, checked against the official manifest). The `current` URL rotates. Ubuntu 24.04.5 LTS, kernel `6.8.0-155-generic`, Open-iSCSI `2.1.9-3ubuntu5.6`, e2fsprogs `1.47.0-2.4~exp1ubuntu4.1`, systemd `255.4-1ubuntu8.19`. The guest already included the tools and had `open-iscsi.service` enabled. On first boot the 180-second readiness check expired. The console showed an RCU stall at about 215 seconds, before any test target existed. The same guest finished cloud-init without a reset. This delay was not an iSCSI login measurement.

This was a supervised adaptation of the [Debian procedure](#reproduce-on-windows), not a new mode in the repository runner. SSH was forwarded only to Windows loopback. The VM had no host disks or shared folders. The remote server was Unraid 7.4.1, using a separate unprivileged instance of the private NOP build **before** the local [portal collision fix](#portal-collision-regression), a private direct Btrfs pool directory and a prechecked, non-default iSCSI port (13260). No existing LUN or client registration was reused. VirtualBox NAT presented the Windows host's LAN address to Unraid. Authorization also required the guest IQN and a unique CHAP secret. Management requests used the temporary server's pinned TLS certificate.

- **Discovery and identity.** SendTargets returned exactly one target, portal group 1. The guest had a single root-owned `0600` node record under `/etc/iscsi`. Wrong CHAP failed with exit 24; correct CHAP produced one session on each side. The dashboard API refused unpublish, RAW growth and deletion while connected. Checked guest identity, by-path link, IQN, serial, LUN 1, capacity, iSCSI transport, absence of mounts and signatures, and a zero-filled new partition before ext4 formatting.
- **Reclaim.** A new 1 GiB RAW file had zero allocated data blocks. With GPT, ext4 and an 8 MiB retained probe, the initial trim left 42,590,208 bytes allocated. A 256 MiB random file raised that to 311,029,760 bytes after sync. Verified the file hash before deletion. Deletion and sync alone left that value unchanged. `fstrim` reduced it to 42,594,304 bytes: **268,435,456 bytes reclaimed**, ending 4,096 bytes above baseline. Each API measurement matched the server's allocated blocks times 512. This is file allocation, not physical SSD discard.
- **Restart and growth.** Cleanly unmounted and logged out. Both sides had zero sessions and no established test TCP connection before the temporary server restart. The target returned without a client; manual login preserved the probe SHA-256. After logout and unpublish, grew the same sparse inode from 1 to 2 GiB and republished. Verified the old filesystem before relocating the backup GPT, extending the partition, running `e2fsck` and growing ext4. The partition reached 2,146,418,176 bytes and the filesystem reported 2,092,781,568 bytes. The target, serial, partition and filesystem UUIDs and retained file hash matched.

### Ubuntu boot login and mounting

The guest boot ID changed on each of three clean reboots. The client unmounted and logged out first. The Windows host, Unraid host and existing TgtDock container stayed up. Times below are UTC observations, not login latency guarantees.

| Guest check | Observed result |
| --- | --- |
| Automatic login alone, 2026-12-15T12:41:42Z | Only the default-interface test node had been set to `automatic`. One session, connected dashboard, active boot service, **no mount**. Manually mounted and verified the probe, then disconnected. |
| Login and mount, 2026-12-15T12:43:05Z | Verified the UUID and type on the reconnected LUN before adding one ext4 entry with `_netdev,nofail`. `findmnt --verify` passed and advised a systemd reload. Reloaded the units before reboot. Both login and mount succeeded without a client command. `iscsiadm -m session`, `findmnt --mountpoint`, the underlying device, both UUIDs, capacity and probe hash agreed. Post-boot fstab verification had no warnings. |
| Target unpublished, 2026-12-15T12:45:54Z | Left the portal running but withdrew the test target after logout. With the same startup and fstab settings, the VM reached `multi-user.target`. There was no session, mount or pending mount job. The local directory stayed empty. No writes were attempted there. |

**`nofail` did not eliminate boot delays.** On the last boot the journal recorded a device timeout at about 113.4 seconds. `open-iscsi.service` ran from 22.536 to 128.747 seconds on the guest monotonic clock (about 106.2 seconds) and failed with exit status 11. The mount unit was inactive. The guest reached `multi-user.target` at 129.015 seconds. This was an absent target, not a broken network or a stopped host.

**Recovery and cleanup.** Republishing alone had not restored the session when checked about nine seconds later. At 2026-12-15T12:46:22Z a targeted manual login and mount using the fstab entry verified the same LUN, GPT partition, ext4 UUID and 8 MiB SHA-256. Restored the guest's original fstab, unmounted, logged out, removed the node and confirmed both ends idle. Deleted only the temporary disk. The private instance exited with code 0; its ports, configuration and data directory were gone at 2026-12-15T12:47:06Z. The original Windows session, TCP connection, NTFS volume and probe hash matched. After clean guest shutdown and unregistration, the immediate media-list check failed. A later read-only check at 2026-12-15T12:48:03Z confirmed the original VM list and no temporary disk, DVD registration or workspace.

This does not establish separate physical Linux PC support, multipath, online Linux split-volume growth, or automatic recovery after a live link failure. The [Debian test](#debian-kernel-initiator-test) did not exercise fstab mounting.

## Inline setup checks

- In both languages on desktop and at 390 px, check `Win + R` → `iscsicpl` → `Enter` and the conditional service prompt before the IQN field and before portal discovery. Switch to Linux and confirm both Windows instructions disappear. Check discovery, address/port, inactive target selection, optional reconnection before Advanced, CHAP username replacement and Favorite Targets in the published disk guide. Switch languages and clients. Four Windows copy actions must preserve the exact values; never display a secret or request a Windows screenshot. Only Linux should show sample IQN and `lsblk` images. Check keyboard expansion, full-size links and reading without images. Confirm the packaged guide contains only the two synthetic Linux examples.

**2026-12-14T07:29:36Z — local checks passed.** With Node 24.19.0 in `web/`, `node --test test/guidance.test.mjs test/i18n.test.mjs` passed all five tests and `npm run build` passed. Covered UTF-8 byte boundaries, setup code reuse, confirmation mismatch and storage availability at the 64 MiB cutoff. Parsed the Unraid template and checked that the code stays masked, blank by default and removable. Rust formatting, six unit tests and Clippy passed in Debian WSL. The Docker Desktop Linux [API test](#local-api-test) verified the authenticated presence flag without disclosing the code, its absence on public status, and a false flag after restart without the variable. The local runtime image built successfully.

The built WebUI used a loopback fixture in ego-browser. Checked first-run help, rejection of code reuse and mismatched passwords, omitted confirmation in the request, the removal reminder and sign-in after simulated restart. A browser overlay intercepted the initial password-form click. Keyboard submission exercised validation; successful enrollment and sign-in used native `requestSubmit()` rather than pointer interaction. Checked blocked storage, creation opening the correct offline disk, explicit publication, separate address and non-default port, target and CHAP name, then the automatic switch to connected guidance and disabled unpublication. Reviewed desktop and 390 px Korean layouts and the English connection state. This fixture did not validate Unraid template application, password manager behavior, real Windows login or first-time user completion without help.

### Candidate GUI trial

**2026-12-16T00:14:43Z — inline matrix and Windows connection passed; first installation assisted.** Unraid 7.4.1, Docker 29.8.2, [GUI trial pair](#local-candidate-pair) (index `0528071e…`), runtime config `sha256:9feb7f9d39035312d9369f1b516821cdd15c23624e686112ea2a92230e9d29d4`, same patched TGT 1.0.99. Host network, explicit IPv4 and non-default ports, UID:GID 99:100, no privilege, all capabilities dropped and no-new-privileges. Separate private tmpfs directories for configuration and one RAW mapping; no Mover or persistence test.

- **Setup boundary.** An administrator used a shell to import the private image, prepare writable directories and stage the template. DockerMan Add Container and Apply worked. Apply exposed the masked setup code. In the Unraid Docker log viewer the latest certificate SHA-256 matched an independent hash of the TLS 1.3 leaf DER before enrollment and after recreation. No setup code, administrator password or private key appeared in those logs. The operator handled the browser warning. Enrollment, removal reminder, Edit → clear code → Apply and password-only login passed. The running environment and saved template had no nonempty code. This does not prove an unaided browser fingerprint comparison or installation from scratch.
- **Guide matrix.** In ego-browser at 1344 × 920 and 390 × 844 CSS pixels in Korean and English, checked the Windows IQN path, Settings IPv4 and NAT guidance, overcommit warning at 64 GiB with about 7.4 GiB available and its removal at 1 GiB. Switched to Linux and back in both creation and waiting views. Checked discovery, inactive IQN, optional Favorites before Advanced, CHAP name replacement and the Favorites check. All 16 keyboard copies (address, non-default port, target IQN and CHAP username in four combinations) matched the dashboard data and expected values in the Windows host clipboard. No password was copied. The panel fit each viewport horizontally. A browser extension intercepted a narrow-screen pointer click; keyboard activation worked. This was not a touch-device test.
- **Examples.** The instructions remained readable with the examples collapsed. Enter and Space expanded and collapsed the Linux examples. Both full-size links opened the expected images in separate tabs without an opener. The runtime guide directory contained only `linux-iqn.png` and `linux-uuid.png`. No Windows guide images were shown.
- **Client.** Fresh VirtualBox guest, user-supplied Korean Windows 11 Pro 26H2 media, local administrator, network disconnected during setup, no host disks or shared folders. With a temporary bridge, the address from Settings → Network & internet → Ethernet properties matched the TCP peer without NAT translation. Read the IQN in iSCSI Initiator → Configuration. Created one offline 1 GiB RAW disk and published it. Discovery found the exact inactive target. Kept Favorite Targets selected, replaced the prefilled CHAP name and logged in. The IQN appeared in Favorites. Windows showed Disk 1, LUN 1 and 1 GiB. TGT, the peer and the Korean desktop dashboard agreed; unpublish was disabled. No helper, guest shell or manual configuration edits were needed for this connection.
- **Release.** Cancelled initialization, took only the blank disk offline and disconnected normally. Windows showed Inactive. TGT and TCP had no active session; the dashboard returned to waiting on refresh. Unpublishing left the disk offline, 1 GiB logical and zero blocks allocated. No formatting, file I/O or reboot login was tested here. The VM shut down normally and the container exited with code 0. Removed the fixtures, including the temporary server image and template, and checked the operating image and original template hash.

### Candidate first use on Unraid

**2026-12-15T21:52:55Z — server setup passed.** Privately transferred and verified the [candidate](#local-candidate-pair) archive. Unraid 7.4.1 with Docker 29.8.2 reported the archive's runtime config ID `sha256:22e352985d1abb4fc9816de80675021a58bddc017bad8525ea7ed96f03624e0e`, not the Docker Desktop OCI index ID. TGT 1.0.99, UID:GID 99:100, host networking, no privileged mode, all capabilities dropped and no-new-privileges. Both listeners used the specified IPv4 and separate non-default ports. Two private empty tmpfs directories provided configuration and one disk location, with no Mover or durability claim.

Fixture preparation used the server shell for image import, directory setup, staging the unmodified [template](../unraid/my-tgtdock.xml) and independent checks. The operator used DockerMan's Add Container form to set the test name, local image, paths, IPs, ports, WebUI link and one-time code. **The masked setup code appeared in DockerMan's Apply output.** Keep that screen private. The user confirmed the self-signed certificate after fingerprint comparison. Enrollment with a different password, the removal reminder, clearing the code in Edit, Apply and password-only sign-in passed. The saved template and running environment had no nonempty code and the reminder disappeared. The new disk form warned at 64 GiB with 7.4 GiB free and cleared the warning at 1 GiB. No storage was filled.

**2026-12-15T22:32:38Z — first GUI connection passed, assisted.** A fresh VirtualBox 7.2.8 VM ran Korean Windows 11 Pro 26H2 build 26300.10248 from user-supplied media, verified in Windows, with a local administrator, NAT, no shared folders and no host disks. An installer restart stalled before networking was enabled; only the disposable installer VM was reset. The guest started the Microsoft iSCSI service and read its IQN in Configuration. The empty portal returned a target error before publication. A server-side socket observation confirmed the translated source IPv4; the guest adapter address alone would have been wrong. This administrative step and certificate verification used a shell. No client shell was used for onboarding.

Created one offline 1 GiB RAW disk in the dashboard and published it explicitly. Discovery on port 13260, target refresh, exact inactive IQN selection, disabling Favorites and replacing the prefilled CHAP name in Advanced led to a successful login. Windows showed Disk 1, LUN 1, matching the server's single session, client IQN and data LUN. The dashboard switched to connected and disabled unpublish. The new disk alone was initialized as GPT; allocation changed from zero to 40 KiB, matching 80 allocated 512-byte blocks, with 1,073,741,824 logical bytes. No volume was formatted. This checks metadata writes, not user file I/O or reclaim.

**2026-12-15T22:37:24Z — safe disconnect passed.** Verified the IET device and LUN, took only the new disk offline, closed Disk Management and disconnected in Initiator. The target became inactive and Favorites was empty. After the next dashboard update, the disk returned to waiting and unpublish became available. TGT had no session and no established iSCSI TCP connection remained. After unpublish the disk was offline, the target was gone and the file retained its size and allocation. The [separate helper test](#windows-portal-identity) confirmed no Windows sessions or iSCSI disks remained. This was not an unassisted install or a full repeat of both language, viewport and clipboard checks.

### Windows portal identity

**2026-12-15T22:43:04Z — reproduced.** A second private instance of the same candidate used a separate blank tmpfs configuration and disk path, loopback-only management and port 13261 on the same storage IP. Windows PowerShell 5.1 returned both IQNs for either `Get-IscsiTarget -IscsiTargetPortal` association. With an IQN published only on 13261, the original helper incorrectly reported a hit on 13260. Neither helper action logs in, and no unauthorized disk connection occurred.

**2026-12-15T22:50:20Z — fixed and verified.** The [helper](../windows/TgtDock.ps1) now checks the exact target's `MSiSCSIInitiator_TargetClass` portal groups for one matching [address and port](https://learn.microsoft.com/en-us/previous-versions/windows/desktop/iscsidisc/msiscsiinitiator-portal). The [regression](../windows/test.ps1) failed before the fix and passed on Windows PowerShell 5.1 and PowerShell 7 after it. In the same guest, the revised helper refreshed a new IQN missing from discovery. `Refresh` and `CheckLogout` passed on both correct pairs and rejected both swapped pairs for each action. Both registrations remained. Guest and server checks found zero sessions and active iSCSI connections. A cached endpoint does not prove current publication. Missing, contradictory or multi-endpoint information is not proof of release. These client scripts and the updated documentation are not inputs to the runtime or sources image stages.

**2026-12-15T22:57:18Z — cleanup passed.** The guest shut down normally. Removed only the disposable VM, virtual disk and test media; kept the installation ISO. Both servers had no iSCSI sessions or established storage connections. One idle management HTTPS connection closed on graceful shutdown. Both test containers exited with code 0. Verified all four ports clear, then removed both test containers, the server-side test tag, temporary template, test credentials, archives and four disposable images. The original template checksum matched and the operating container retained its identity and running state.

## WebUI language checks

**2026-12-14T07:11:42Z — local checks passed.** In `web/` with Node 24.19.0, run `npm ci --no-fund --no-audit`, `node --test test/i18n.test.mjs` (two tests) and `npm run build`. TypeScript checks the Korean catalog against the English keys and message signatures. The tests cover value preservation, counts and API error mapping.

The built dashboard ran in ego-browser with a loopback fixture API. A simulated `ko-KR` browser opened setup in Korean; `fr-FR` opened sign-in in English. Changing the language preserved the typed password and translated the existing error. Both saved choices overrode browser defaults. With browser storage blocked, switching still worked on the current page. Checked the page title and language, capacity warning and accessible name, disk creation panel, exact disk and image names in deletion prompts, PowerShell command text, grouped counts and a rejected image confirmation. Desktop and 390 px dashboard screenshots showed the Korean labels without horizontal overflow. No production server, real login or disk operation was involved. This does not establish live dashboard acceptance (3.2).

### Unraid installation and live WebUI checks

- **2026-12-15T06:17:59Z — existing single-location install.** Unraid 7.4.1, Docker 29.8.2, Windows build 26300, [private runtime and mounts](#windows-restart-with-probes-enabled). The packaged TGT source identified 1.0.99 at the pinned revision, with the project patch. The direct Btrfs storage share was pool-only with no secondary destination. The saved template matched the running image, two writable binds (configuration and disk storage), IPs, ports and WebUI label. Both listeners used only their configured IPv4 addresses. Autostart was on, host networking was in use, UID:GID was 99:100, privilege was off, no devices or added capabilities were present, all capabilities were dropped and no new privileges was set. The setup code was masked and empty. Private directories were mode 0700; the database and TLS key were 0600. The Unraid shortcut opened the HTTPS sign-in page. Without a session the status operation returned 200 and the dashboard operation returned 401.
- **2026-12-15T06:21:55Z — live dashboard.** After operator sign-in and reload, the page showed the correct portal, one waiting disk and one connected test disk. The two 1 GiB virtual sizes, 10.4 and 18.39 MiB allocations and separate storage capacity matched the backing filesystem. HTTP/2 refreshes were about six seconds apart. On 1905 px desktop and at 390 px in both English and Korean, verified the Windows initiator path, portal, inactive target, optional Favorite Targets before Advanced, CHAP username replacement, recovery commands and existing-data warning. All four copy handlers passed the expected values to a temporary in-page clipboard stub without touching the system clipboard. Unpublish was disabled on the connected disk. The creation form defaulted to RAW, masked CHAP and required explicit overcommit acknowledgment for an oversized request. No form was submitted. Switching to Linux exposed the sample links; the IQN example expanded by keyboard. Neither the page nor the drawers overflowed horizontally. Restored the original language preference and viewport. No production disk or mount was changed.
- **2026-12-15T06:23:34Z — isolated Docker Desktop Linux.** The deployed build and local runtime matched by server, engine and WebUI entry file hashes. On a private loopback with two empty tmpfs locations (96 and 128 MiB), verified HTTPS assets, first enrollment via API, authenticated setup-code presence, cookie flags and ordering, logout, password-only login and origin enforcement. An ordinary child directory was ignored. A 1 GiB creation required explicit overcommit, appeared only on the selected extra location and stayed offline until published. The [mount matrix](#local-mount-recovery-test) used the matching API-test build: six mapping cases and three expected startup refusals passed. Test containers and volumes were removed.
- **2026-12-15T06:24:30Z — storage exposure follow-up.** A broader authenticated SMB share included the storage and backup directory names. The Windows account could query metadata for the image and backup directories but not the private configuration directory. No file contents were requested over SMB. Directory visibility does not prove file readability. Review effective share exclusions before relying on isolation.

### Separate Unraid template with two storage mappings

- **2026-12-15T09:49:05Z — fresh test instance.** Applied a separate user template in Unraid DockerMan’s Add Container page using the same private image. Used three empty, dedicated temporary directories for configuration, default storage and extra storage. The two storage paths shared one backing filesystem. Both were bind mounts, not two independent pools. The management service listened only on the management IPv4 address at port 18326. The iSCSI service listened only on loopback at port 13260. Verified UID:GID 99:100, host mode, privilege off, all capabilities dropped, no new privileges and zero targets before enrollment. To avoid saving a setup code in the template, the test variant supplied it through a private temporary environment file instead of the standard masked field.
- **2026-12-15T09:51:11Z — enrollment and placement passed.** Matched the self-signed certificate fingerprint to the server before enrollment. The browser rejected setup-code reuse and a mismatched confirmation. Initial registration opened the empty inventory with both locations listed separately and a reminder to clear the code. Created one 1 GiB RAW disk per location through the WebUI. Each was selected offline after creation. The database inode matched the file in its intended host directory; both initially allocated zero blocks. Publishing only the extra disk kept its panel open and showed the loopback portal with the non-default port. After reload only that disk was published at LUN 1. No client was attached to the temporary instance.
- **2026-12-15T09:52:30Z — offline operations passed.** Unpublishing removed the export and preserved the file. Growing the extra disk to 2 GiB retained its inode. An incorrect deletion name was rejected; cancellation preserved the image. Exact-name confirmation removed only the extra disk. The default image still had its original inode and size. Removed the other test disk through the WebUI and confirmed the empty inventory. A browser extension overlaid the logout button; keyboard logout returned to password-only sign-in.
- **2026-12-15T09:54:27Z — cleanup verified.** The temporary instance exited with code 0. Its container, template, temporary paths, setup material and listeners were removed. The original template checksum, running container start time, Windows connection and one persistent session were unchanged. The original NTFS probe hash still matched.

The template was prepared with shell assistance. The live Windows client used a disposable disk, not a disposable PC. See the [dashboard and client checks](tasks/initial-release.md#task-3-deliver-the-dashboard-and-client-setup).

## Image review checks

**2026-12-14T06:59:41Z — local checks passed.** The [API test](#local-api-test) used a 96 MiB tmpfs and disposable 1 GiB sparse images. Differently allocated but byte-identical images grouped together. A last-byte difference did not match. Registered images were protected and published images excluded. Tests rejected unauthenticated requests, a foreign origin, a path in place of a scan ID, stale selections, changed storage identity, a held file lock, same-size rewrites, symlink and hard link candidates, and a failed TGT query.

A quarantine survived restart. Restore refused a name collision and later succeeded without overwriting data. Direct purge, a wrong name and substitution of a different file at the quarantine path were rejected. Confirmed purge removed only the selected image. The nine-case mount matrix checked skipped locations and live targets. The desktop browser used fixture data to exercise comparison, quarantine, restore and rejected/confirmed deletion. A 390 px check covered the inventory panel. Rust tests, Clippy, web and runtime builds passed. No production images were scanned. Large-array throughput, Unraid filesystem support for no-replace rename and physical space recovery after purge remain unverified.

## Integrated beta.6 local checks

**2026-12-26T00:57:34Z — Debian WSL2, Linux 5.15.167.4, UID:GID 99:100, no effective capabilities, separate loopback and capped disposable tmpfs.** On the integrated service, the restart, engine-health, split-boundary and client link fixtures passed again. A separate authenticated wire check also repeated capacity hysteresis, refusal of overcommit at critical pressure, independent I/O, repeated RAW and split ENOSPC events across restart, a locked event database, and reserve release/reprobe/refill after restart at zero free space. Rust 1.91.1 locked offline tests: 25 passed, one Btrfs-only test ignored; Clippy with warnings denied and formatting passed. Node 24 dashboard build and 15 tests passed. This does not replace the Docker build, API, engine, mount and fault suites on the final tree. Docker Desktop stayed stopped.

## Offline snapshot protocol

Use a new disposable `boundary-test` instance with the restart test's capped tmpfs mounts and `/snapshot-test.py`. The first phase runs the production binary without preload. The second phase explicitly opts into a **test-only sparse clone stand-in**, not a production fallback. The interposer also terminates the test process immediately after linking, exchanging or unlinking a part.

**2026-12-26T00:51:49Z — isolated Debian WSL2.** Real tmpfs refused RAW and split clones without exposing copies. Emulated clones exercised independent data changes, SHA-256 checks, missing and altered parts (including preserved mtime), orphan protection, insufficient space on the second mapping, typed confirmation and same-layout restore. Both formats retained the original recovery set, target/access settings and authenticated data after restart and explicit publication. Confirmed integrity invalidation, growth refusal, interrupted creation/deletion, a real engine exit during verification and a process exit between exchanges. The mixed generation stayed unpublished and could not be modified. This does **not** demonstrate physical Reflink or power-loss durability.

Dashboard fixture: English at 1280 px and Korean at 360 px displayed mismatch offsets and the two-field restore confirmation without horizontal overflow. Verified the selected ID, typed ID and disk name in the submitted mock request, not a live browser restore.

Still required on an authorized disposable Reflink-capable filesystem: run without any interposer, check extent sharing and space before/after writes, sync, restore and delete on both layouts. Exercise ENOSPC, interruption and remount. Do not infer real CoW support from the protocol fixture.

## Offline integrity checks

Run `/integrity-test.py` in a new `boundary-test` fixture on the same capped disposable tmpfs mounts as the restart test. Its test-only preload pauses a 1 MiB offline read. Test both RAW and two-location split disks, never a real image. **2026-12-26T00:54:41Z — passed on isolated Debian WSL2.** Baselines survived restart. Same-size changes, a punched hole, a new block and changes on both sides of a part boundary produced the expected offsets without touching the images. Missing/replaced parts or checksum files, a competing lock, damaged or reordered records, low config space, a concurrent mutation, cancellation and process kill did not produce a verified result. Tested exclusion of publication, cleanup-related scans, growth, deletion and optimization, stale baselines before authenticated writes and UNMAP (confirmed zero readback) and after growth, retained differences and explicit reset. Restore invalidation is covered by the separate snapshot fixture.

## Client communication and reconnection

Run `/link-test.py` in a fresh isolated API fixture with the same disposable tmpfs mounts and private loopback as the restart test. No host networking changes. Use real probe intervals. Check both pulse settings and each locally allowed policy. A paused application can still ACK TCP; also strand traffic in both directions and break the relay. Repeat separately on an authorized Windows client and physical switch. Record session, application and volume outcomes separately. Do not replay a write whose response was lost.

**2026-12-26T00:35:10Z — private Debian WSL2 fixture:** before the fix a second authenticated login with the same IQN/ISID displaced the writer. Afterward, retries with zero TSIH, matching TSIH and same or different CID were refused, including while unresponsive. The original remained usable until expiry. In 24 concurrent cases (host cubic or Reno, pulse off/on), 1/5/15/30 s stalls starting just after login survived. At 30 s starting with an unanswered probe, three had expired and one was still delayed and expired shortly afterward. TGT ends one expired session per work tick. All 60 s cases expired. Stale tags did not reset contact. Abrupt client exit and simulated relay loss required fresh CHAP login; incorrect CHAP was refused. IQN, LUN 1, serial and flushed patterns matched. Unacknowledged writes in the timed stalls were observed on readback, not retried; this is not a durability guarantee. BBR unavailable. No Windows, kernel initiator or physical switch result is implied.

## Engine health and automatic recovery

Use the [engine fixture](../docker/engine-health-test.py) in the same isolated instance as the restart test below, substituting `/engine-health-test.py` on a new set of disposable mounts. The fixture stops and kills only its own foreground TGT and temporarily occupies the isolated loopback port. Check a rejected wrong management peer, read-only `/app/tgtdock --health`, independent detection of unresponsive control, recovery after confirmed exit, quarantined active split and RAW sessions, original authenticated access and flushed data, a second crash, a port conflict and a simultaneous stop. Verify the replacement stays alive while an active session drains. **2026-12-26T00:22:16Z — passed in the private Debian WSL2 fixture** with a real TGT child and the built management binary, including wrong-peer rejection. This does not test Docker's health scheduling or any external orchestrator.

## Shutdown evidence and restart

Run the [restart test](../docker/restart-test.py) in the `boundary-test` image below with the same `/disks` mounts, `--tmpfs /config:uid=99,gid=100,size=96m --entrypoint python3` and `/restart-test.py` after the image name. Use only an empty isolated instance. The fixture destroys its own test configuration.

**2026-12-26T00:10:10Z — Debian WSL2, same isolation as the boundary fixture.** Authenticated loopback FLUSH and readback survived normal drain and process-group termination. Killing the service mid-write and again during replay preserved the complete new request on the next verified restore. Missing and replaced images and corrupt redo did not prevent independent RAW access. Checked interrupted deletion, legacy shutdown evidence, missing and corrupt databases and enrollment mismatch. A SIGKILL does not simulate loss of host page cache, controller cache or power. Abrupt shutdown of a separate disposable host and the Docker invocation remain unverified.

## Split boundary recovery

Use fresh, size-limited tmpfs only. This fixture fills a disposable filesystem and deliberately kills its own TGT. The fault interposer is confined to the separate test target.

```sh
docker build --target boundary-test -t tgtdock:boundary-test .
docker run --rm --network=none --cap-drop=ALL --tmpfs /disks:uid=99,gid=100,size=96m --tmpfs /disks/extra:uid=99,gid=100,size=88m tgtdock:boundary-test
```

**2026-12-26T00:02:48Z — local fixture scope.** The earlier 128 KiB request changed only the first 64 KiB on failure. With the patched backend, [wire checks](../docker/boundary-test.py) on Debian WSL2 5.15.167.4, GCC 14.2, private mount, PID, user and network namespaces (UID 99, no effective capabilities) preserved both halves on full storage or insufficient combined log + data space. Checked missing parts, FUA, VPD limits, repeat, punch, rejected descriptors, overlapping requests, FLUSH, live growth and another LUN during a stalled write. [Fault injection](../docker/boundary-fault.c) covered short writes, ENOSPC, sync and unlink errors, exits during write and repeated replay, damaged records, replaced images, appended layout and unrelated markers. These are process interruptions, not power-loss tests. Docker build/run of the new target, Windows, persistent filesystems and physical durability remain unverified.

## Split image checks

Use `docker/split-test.py` in the isolated exported `api-test` root described below, with fresh Btrfs filesystems at `/disks` and `/disks/extra` (512 and 768 MiB), a 192 MiB `/config` tmpfs and only loopback. Never use real storage. Check invalid layouts, a 500 GiB virtual disk with 125 sparse parts, placement, SCSI capacity, boundary reads and writes, physical bytes, flush, discard, incremental tracking, per-mount sharing, growth across short parts, restart, missing and replaced files, cleanup protection and deletion. Run the existing RAW suites separately.

**2026-12-14T12:48:38Z — isolated local checks passed.** Docker Desktop 29.8.2, exported `api-test` root `sha256:c0aa9df6c0d72…`, Debian WSL2 5.15.167.4, btrfs-progs 6.14, UID 99, private mount, PID and network namespaces. The [split test](../docker/split-test.py) used the two loop images above. `iscsi-readcapacity16` reported one 500 GiB LUN. All 125 parts initially had zero allocated blocks; placement was 196 and 304 GiB of logical capacity. QEMU read back a 128 KiB boundary write, also verified directly on both filesystems. A 1 KiB boundary update triggered 128 KiB of incremental inspection. Six identical blocks yielded four local matches. One additional RAW disk matched a local part; independent writes and RAW deletion preserved the split disk.

- Restart restored the export. Growth to 501 then 506 GiB preserved all original inodes and data across the short-part boundary. Renaming a part to `.raw` while published blocked a new login, prevented startup restoration and did not offer the file for cleanup. A same-size substitute failed publication. Restoring the original allowed readback and confirmed deletion. The existing RAW API, engine, Btrfs ioctl, login-priority and idle suites also passed.
- A local browser fixture verified the RAW default, all four part sizes, combined capacity, the two-location create payload, and Korean split summaries without horizontal overflow at 390 px. It did not connect to Unraid.

The [Unraid and Windows field trial](#windows-split-disk-on-two-unraid-filesystems) covers two direct mounts and one client. A [separate isolated test](#isolated-interruption-and-recovery-trial) filled one member and observed a partial write. Descriptor and memory limits, prolonged random I/O, interrupted multi-file operations and power-loss recovery remain open. Splitting does not provide redundancy or atomic multi-file writes.

### Online split expansion

Run the [split test](../docker/split-test.py) in the same isolated environment. The test uses the Debian bookworm `api-test` image's libiscsi7 (1.19.0, amd64) for a persistent session with automatic reconnection disabled. Check waiting growth, continuous writes to existing space, capacity-change notification, READ CAPACITY(16), writes across the old end and in the last new block, and readback after restart. Reject shrink, missing parts, unconfirmed overcommit and published RAW growth. Inject a failure saving the final layout after preparation; verify that the old size survives a restart without adopting or deleting unused files.

**2026-12-14T13:36:55Z — isolated local checks passed.** Docker Desktop 29.8.2, `api-test` root `sha256:d838ce03a8031…`, Debian WSL2 5.15.167.4 and btrfs-progs 6.14, with the same two disposable mounts and UID 99 as above. The published LUN grew from 500 to 501 GiB while waiting. During 501 → 506 GiB growth the client completed 17 write/read cycles in existing space. It handled one 06/2A/09 response by retrying the rejected command and confirmed capacity and new data on the same session. Both new and old data survived restart. This tests an initiator that handles Unit Attention, not automatic rescan on every OS.

- A SQLite trigger rejected the final 507 GiB save. The LUN remained at 506 GiB and restarted there. A separate fixture then simulated a committed 507 GiB layout with TGT still at 506 GiB. The dashboard required review, a second growth was refused, and restart restored 507 GiB with the prior data intact. Offline expansion to 508 GiB also passed. The separate RAW Btrfs and ioctl checks passed, including authenticated maintenance interruption, change tracking and idle scheduling.
- A local browser fixture submitted total sizes from the waiting and connected split views in English and Korean, checked the Windows and Linux rescan hints and found no horizontal overflow at 390 px. The published RAW view had no expansion button.

Repeat on dedicated disposable Windows and Linux clients before claiming host support. Test sustained application load, loss of the activation acknowledgement, power loss, low space and descriptor exhaustion only in isolation. Never run fault injection or raw boundary tests against real disks.

### Windows split disk on two Unraid filesystems

**2026-12-15T11:05:48Z to 2026-12-15T11:17:50Z — functional field trial passed.** Same [private image, server, client and runtime restrictions](#windows-reclaim-on-four-unraid-mappings). A separate container used two private direct mounts on distinct filesystems (Btrfs pool and XFS array disk), a temporary portal and a single nonpersistent CHAP client. All writes went through NTFS on a new disposable disk, not directly to host parts or a physical disk. The existing Windows PC was not a dedicated test client.

- **Creation and waiting growth.** Expected one LUN with sparse parts on both mounts. At 2026-12-15T11:09:31Z eight 1 GiB parts used zero blocks: five on XFS, one on Btrfs, then two on XFS. The published disk grew to 9 GiB before login. The added XFS part was sparse and the original entries and inodes matched. Windows saw one blank 9 GiB disk. Verified target, serial and disk identity before GPT and quick NTFS format without a drive letter.
- **Cross-filesystem I/O.** Matched the partition offset and NTFS extent map before and after writing two 128 KiB ranges spanning the 5 GiB and 6 GiB logical boundaries (XFS to Btrfs, then Btrfs to XFS). Flushed and read both back successfully by 2026-12-15T11:11:27Z. Allocation appeared on both filesystems. This tests file data across boundaries, not the number or atomicity of SCSI commands.
- **Connected growth.** At 2026-12-15T11:12:16Z the server grew from 9 to 12 GiB while the client ran a 64 KiB write, flush and readback loop in existing space. Three XFS parts were appended. The test harness failed to parse the initial response, so the request was **not** repeated. The server terminal recorded success. A fresh check verified the saved layout, unchanged prefix, exact LUN size of 12,884,901,888 bytes, same Windows session and TCP connection, and the last loop write's SHA-256. The loop count and exact overlap with activation are unverified. Windows recorded disk event 151 at 2026-12-15T11:12:17.2747743Z. The larger disk was already visible before a targeted `Update-Disk`; no global rescan or reconnect was needed.
- **Guest expansion.** The partition and NTFS still measured 9,645,850,624 and 9,645,846,528 bytes. On the verified partition only, `Resize-Partition` to `Get-PartitionSupportedSize`'s maximum extended them to 12,868,107,776 and 12,868,104,192 bytes by 2026-12-15T11:13:06Z. Disk, partition and volume IDs matched. A new 1,536 MiB random file had a contiguous extent crossing the old 9 GiB end. Its SHA-256 matched. The dashboard and host reported 7,057,928,192 allocated bytes across the parts before logout.
- **Restart and cleanup.** After non-forced dismount, offline transition and verified logout on both sides, the temporary instance exited with code 0 and restarted at 2026-12-15T11:13:55Z. It restored the same 12 GiB LUN and all 12 part identities. After manual reconnect, the expanded NTFS volume and all five file hashes matched by 2026-12-15T11:16:25Z. Released the session normally, removed only the temporary portal, unpublished and deleted the split disk via the API and confirmed no part files remained. The container exited with code 0. Removed the temporary instance, credentials and directories. At 2026-12-15T11:17:50Z the original container start time, persistent session, TCP connection, disk and volume identities and retained probe hash still matched.

## Btrfs maintenance checks

**Experimental.** The [direct-mount Unraid trial](#btrfs-sharing-and-schedules-on-unraid) covers one pool and one Windows PC. Never use production images. Rust unit tests cover analysis, session eligibility, cancellation and UTC scheduling. To test the real ioctl on a disposable direct Btrfs directory, run `TGTD_TEST_BTRFS=/path/to/disposable-directory cargo test --locked btrfs_sharing_preserves_independent_writes -- --ignored`. The test uses temporary files only, checks both kinds of matches, rejects differing bytes and verifies independent writes.

**2026-12-14T09:43:47Z — isolated local checks passed.** Debian WSL2 (5.15.167.4, btrfs-progs 6.14), a disposable 512 MiB Btrfs loop image and the exported Docker `api-test` filesystem (`sha256:17b7711f81f05…`) ran [the integration test](../docker/btrfs-test.py) as UID 99 in private mount, PID and loopback-only network namespaces. For reproduction, place the script at `/btrfs-test.py` in an isolated `api-test` root, use separate fresh writable tmpfs `/config` and disposable Btrfs `/disks`, and run `python3 /btrfs-test.py` instead of the standard entrypoint. The application itself does not mount storage or require elevated permissions.

- QEMU kept one CHAP session open; that disk was skipped and the client read back its pattern. Both manual operations selected the waiting and offline disks, matched 448 KiB of 512 KiB scanned and returned the original targets. A subsequent 64 KiB write did not affect the other ranges or disk. The separate Btrfs ioctl test passed, including rejection of differing data. These are logical matches, not measured savings.
- Rust tests, Clippy, formatting, the Docker tmpfs API suite, Node 24 web build and nine web tests passed. Browser fixtures exercised schedule saving, analysis, cancellation, busy controls, connected status and a 390 px frame. This local run did not test Unraid mappings, interrupted maintenance or unattended overnight operation.

**2026-12-14T10:08:48Z — local schedule checks passed.** Rust tests covered legacy SQLite migration, Seoul date rollover, New York daylight-saving gaps and repeats, invalid input and disabling. Docker API checks covered omitted zones, explicit Asia/Seoul, zone validation and retaining the disabled preference across restart. Browser fixtures confirmed the Seoul 04:00 default, 24 hour options and 60 minute options, a zone-only change, 23:59 America/New_York, a 390 px frame, Korean and English, and unchanged legacy 19:00 UTC. No overnight field trial.

**2026-12-14T10:47:21Z — incremental scan checks passed.** The exported `api-test` root (`sha256:1c91256b2785…`) used private mount, PID and network namespaces, a fresh 512 MiB Btrfs loop image and a 192 MiB configuration tmpfs. Three QEMU iSCSI disks had 768 KiB of eligible data. A clean repeat examined zero image data blocks. After a rewrite, UNMAP, new data, a service restart and a separate full analysis, optimization reused all three disk records, scanned 128 KiB and matched 64 KiB. A 1 KiB write straddling a block boundary triggered two blocks. A truncated change map caused a full scan while preserving the manually offline disk and client data. These are small-sample correctness checks, not throughput or space savings measurements. The Btrfs ioctl test, Docker engine/API tests, Rust tests and Clippy, WebUI tests and build passed. Browser fixtures verified the incremental count, zero-data result and cache warning in Korean or English.

**2026-12-14T11:53:28Z — local login priority checks passed.** Docker Desktop 29.8.2, exported `api-test` root (`sha256:94786047370b…`), Debian WSL2 5.15.167.4, btrfs-progs 6.14, private mount/PID/network namespaces, UID 99, a new 512 MiB Btrfs loop image and a 192 MiB configuration tmpfs. The test briefly stopped only the TgtDock process during analysis and again during optimization, leaving TGT live. Discovery still listed the target. Rejected CHAP and IQN attempts left the job untouched. A valid QEMU iSCSI login signaled the whole job while the scanner held the lock. The client could not finish its write until the scanner resumed and yielded. Both jobs reported `preempted`; readback, the next optimization and a subsequent 64 KiB incremental check passed. The separate Btrfs ioctl test, 14 Rust tests, Clippy, formatting, both Docker smoke tests, nine WebUI tests and the Node 24 build passed. This does not measure handoff latency on a loaded server.

**2026-12-14T12:17:33Z — local idle and per-disk checks passed.** Docker Desktop 29.8.2, exported `api-test` root (`sha256:3f4b09e425bb…`), Debian WSL2 5.15.167.4, btrfs-progs 6.14, private mount/PID/network namespaces, UID 99, a fresh 512 MiB Btrfs loop image and 192 MiB configuration tmpfs. With one-minute idle mode saved across restart, a QEMU client changed 64 KiB and disconnected. The automatic run reused three records and scanned 64 KiB. After a read-only connection, a separate analysis report remained untouched for 82 seconds. When a previously excluded disk joined, two records were reused and only five of twelve blocks scanned. A corrupt change map rebuilt one disk, not its two peers. Disks optimized apart rejoined with three records reused, zero newly scanned bytes and matches confirmed by candidate reads. Both login-priority tests passed. Rust (15 tests plus the isolated ioctl), Clippy, formatting, Docker engine/API, nine web tests and the Node 24 build passed. A browser fixture exercised saving the 10-minute default, English and Korean summaries, 24/60 clock options and a 390 px Korean viewport. No Unraid standby or large-scale performance measurements.

For incremental checks, use at least 128 MiB of free space on the disposable `/config` mount. Run `docker/btrfs-test.py` with the matching patched TGT build. Verify clean reruns, existing candidates, new and discarded data, repeat exports, restart, full analysis without consuming changes, writes crossing a 64 KiB boundary and full fallback on a broken map. Compare `scanned` with changed data, not with the virtual size. Rust tests also check index corruption, changed membership, cancellation and invalidation of obsolete candidates. Expect only the affected disk to rebuild after corrupting its bitmap. Compare disks optimized apart on reunion: all valid records should be reused and cross-run matches byte-verified even if no new blocks were scanned.

For idle checks allow at least three minutes. With a one-minute setting, restart, change one 64 KiB block over iSCSI, disconnect and verify the delayed automatic run. Reconnect read-only and check that the latest analysis report is not replaced. Also test a complete session between observations, a connected but inactive PC, a manual stop, mixed idle ages and invalid combinations of daily and idle settings. On a disposable Unraid host separately observe drive standby with the dashboard closed and no other clients. Do not infer spin-down from zero scanned bytes.

### Btrfs sharing and schedules on Unraid

**2026-12-15T11:25:53Z to 2026-12-15T11:39:15Z — functional trial passed.** Same [private image, runtime restrictions and Windows PC](#windows-reclaim-on-four-unraid-mappings), separate temporary instance, private direct Btrfs pool mount, btrfs-progs 7.3 and no production images mapped. Created three sparse 1 GiB RAW disks. Checked each new target, serial and blank disk before GPT and NTFS format with 64 KiB allocation units and no drive letters. The first two disks each held two identical 192 MiB files and a distinct 1 MiB control. The third initially held two identical 16 MiB files and a different control.

- **Selection and analysis.** With the first disk offline, second waiting and third connected, both analysis and optimization selected only the first two. The active session stayed connected and its test data remained readable. Both jobs examined 828,768,256 bytes and matched 613,351,424 bytes. Analysis alone left the RAW checksums and exclusive byte counts unchanged. A separate analysis was cancelled at 2026-12-15T11:30:36Z and reported `cancelled`.
- **Physical sharing.** After optimization, the original inodes, 1 GiB lengths and full RAW SHA-256 hashes still matched. For each file, `btrfs filesystem du --raw -s` initially reported 414,547,968 total bytes, all exclusive. Totals stayed constant, but exclusive bytes dropped to 7,008,256 and 7,110,656. The corresponding non-exclusive ranges were 407,539,712 and 407,437,312 bytes. These per-file counts overlap. Do not add them or treat the logical matches as space returned to the pool. At 2026-12-15T11:31:07Z an unchanged repeat reused both records and scanned zero new bytes.
- **Login priority and independent writes.** At 2026-12-15T11:31:26Z a normal Windows CHAP login to the waiting target preempted analysis after 79,167,488 scanned bytes. Rewrote one aligned 64 KiB block in one copy. The other copy, control file and the entire offline RAW retained their hashes. A subsequent full analysis matched exactly 65,536 fewer bytes. The next optimization reused both records and scanned 655,360 bytes, including other guest writes, not just the payload. Added a matching 192 MiB file on the third disk and disconnected it. At 2026-12-15T11:32:21Z a login preempted optimization after 64,159,744 scanned and 57,540,608 matched bytes. In both cases the job reported `preempted` and the client read its data. A subsequent optimization completed; its clean repeat reused three records and scanned zero new bytes. No index limit or cache error was reported.
- **Idle mode.** Saved a one-minute interval and restarted the temporary instance. Windows connected to the third disk, changed a 64 KiB block and stayed connected beyond a minute. No job was reported at 2026-12-15T11:34:17Z. The server showed no active test client at 2026-12-15T11:34:21.099Z. By 2026-12-15T11:35:30.201Z the automatic run had completed, reusing all three records and scanning 458,752 bytes. This is an observation window, not an exact start time. Windows can also write filesystem metadata.
- **Daily mode.** Set the temporary schedule to `20:37` in `Asia/Seoul` (due 2026-12-15T11:37:00Z) and restarted before the due minute. No server clock changes or manual job requests. By 2026-12-15T11:37:03.118Z the local date was claimed and the job had completed with three records reused and 589,824 bytes scanned. Restarted again in the same minute. The new process still had an empty job report at 2026-12-15T11:38:02Z, after the minute ended. Disabled scheduling and confirmed the zone remained saved. This was one supervised run, not an overnight or multi-day test.
- **Integrity and cleanup.** Reconnected each test disk and checked the original and modified file hashes, including the third disk's additional copy. All matched. Disconnected normally, verified no temporary sessions, removed the temporary portal and deleted only the three test disks through the API. No targets, RAW files or fingerprint records remained in the instance. It exited with code 0 at 2026-12-15T11:38:51Z. Removed its container, credentials and private directories. The original service start time, persistent Windows session, TCP connection, disk and volume identities and retained SHA-256 still matched at 2026-12-15T11:39:15Z.

### Remaining isolated Btrfs checks

The supervised single-mount trial does not cover unattended overnight runs, drive standby, cache pressure or failure recovery. Keep destructive and multi-mapping tests isolated.

- On an isolated server with disposable disks, capture sizes, inodes and checksums before and after analysis and optimization. Include same-file repeats, multiple disks, different data, sparse areas and another mapping. Check actual shared extents separately from matching bytes. Repeat after modifying just one client copy.
- Include an offline disk, a waiting target and a connected PC. Verify connected I/O continues and waiting targets remain discoverable. Check bad IQN and CHAP attempts do not stop work. Race an authenticated login against preparation, scanning and cache replacement. Expect the entire job to yield, existing shares to remain intact, and first I/O to wait for safe release. Check data and subsequent incremental scans. Cancel midway, fail a query or ioctl and restart mid-job. Check that disk management is blocked during work. Never force a session off.
- Check a 04:00 Asia/Seoul schedule at 19:00 UTC the previous day, including browser closure, service restart, changing the management PC’s time zone and disabling. Confirm a migrated UTC row keeps its time and previous claim. Reject invalid zones and times, skip nonexistent local minutes and claim a repeated minute just once. Check 00:00 and 23:59, both languages, concurrent requests and narrow screens. Verify non-Btrfs mappings, unavailable mounts, stale identities, links and orphan files cannot be optimized.

## Runtime source and notices

Build the final runtime locally. From a stopped disposable container, copy `/usr/share/doc/tgtdock/` to a fresh temporary directory. Verify the TGT archive hash and compare the Dockerfile, patch, headers and license files to the source checkout. Follow the [offline rebuild steps](../THIRD_PARTY_NOTICES.md) and confirm that all eight patched upstream files retain dated notices. Compare the bundled dashboard licenses against the installed packages after `npm ci`. Review the [distribution terms](../THIRD_PARTY_NOTICES.md) and changes to the packaged dependencies before authorizing a version tag.

### Docker Hub release checks

From an x86-64 Linux checkout, build and compare the source and runtime images without publishing:

```sh
docker build --target runtime -t tgtdock:ci .
docker build --target sources -t tgtdock:ci-source .
bash .github/scripts/verify-images.sh tgtdock:ci tgtdock:ci-source
```

Confirm that `main` runs this check and skips publishing. The `dockerhub` GitHub environment must allow only tags matching `v*.*.*`. Configure `DOCKERHUB_USERNAME` and an expiring read/write `DOCKERHUB_TOKEN` there, not in the checkout. Recheck the policy after changes to visibility. Rotate the token before expiration.

Only after release approval, create a new tag on a reviewed commit on `main` (for example `v0.1.0-alpha.1`). Supported suffixes are `-alpha.N`, `-beta.N` and `-rc.N`. Do not move a published tag. After CI, check both [Docker Hub tags](https://hub.docker.com/r/ahhgo326/tgtdock/tags), pull the exact pair on a clean machine, verify their revision labels and run the comparison again. Keep the corresponding sources available. Test the template on disposable storage before changing its default image.

## Local engine smoke test

```sh
docker build --target engine-test -t tgtdock:engine-test .
docker run --rm --network=none --cap-drop=ALL tgtdock:engine-test
```

This exercises an isolated loopback portal as UID 99, negative and positive discovery checks, CHAP login, READ CAPACITY on a 1 GiB sparse test file, unpublication, and daemon shutdown. A Docker Desktop Linux run passed. TGT could not lower its OOM score or raise its file limit; these warnings did not prevent the test. This is not a Windows I/O or space-reclaim test.

## Reported disk type

Run the [API test](../docker/api-test.py) and [wire test](../docker/read-pulse-test.py) in the isolated `api-test` image. Check the HDD default, authenticated offline selection, publication, changes with and without a connected client, and restoration after restart. Verify VPD B1 independently of the dashboard. Reissue INQUIRY on the same iSCSI session: the nominal rate must change from 7200 to 1 and back without logout. Keep the existing data, identity and UNMAP checks.

For optional Windows validation use a disposable target. Compare the same serial and capacity before and after changing the type. Record what the OS displays immediately and after a safe logout and login separately. A wire-level pass does not establish Windows Task Manager behavior.

## Read pulse

Build the `api-test` image as below, then run the [wire test](../docker/read-pulse-test.py) with no network or capabilities. The fixture creates its own temporary RAW image. It tests normal login, a multi-PDU 64 KiB READ(10), exact data, both reserved tags, no status sequence advance, silence after non-read commands, no idle repeats and closing with a pending timer. Also run the API test with `-e TGTDOCK_READ_PULSE=1` to check CHAP, real QEMU I/O, shutdown and silent-client expiry with the feature enabled.

```sh
docker run --rm --network=none --cap-drop=ALL --entrypoint python3 tgtdock:api-test /read-pulse-test.py
```

**Per-disk policy regression.** The wire test switches the same TCP session between enabled and disabled, including repeated enable, with unset, `0`, `true` and `1` server defaults. Verify the next qualifying read follows each change and the sequence numbers and payload still match. The API test checks authentication, offline configuration, live QEMU updates, TGT parameters, unchanged probes, restart and return to inheritance. Linux unit tests cover legacy JSON and invalid modes. With two disposable targets, switch the server default from `1` to `0` and back between clean restarts. Check that explicit modes survive, the other target does not change during a live update, and returning to inheritance uses the current default. In the dashboard, check both languages, a narrow screen, selection persistence, and that the details panel stays open after each change.

**2026-12-17T02:06:01Z to 2026-12-17T02:11:10Z — one Windows 11 / Unraid trial, not a same-disk crossover.** A separate non-root, capability-free TGT container used the beta.1 base, the candidate TCP patch, host networking on a separate portal, CHAP and both ACLs, a disposable 8 GiB RAW image on the Btrfs SSD pool and a 2.5 GbE client through a Hyper-V switch. No background ping. DiskSpd 2.3 used a 5 GiB deterministic, allocated file, `-b64K -r4K -o1 -t1 -n -W1 -d30 -L -w0 -Su`. Three consecutive windows yielded 135.17, 132.16 and 130.84 MiB/s and 4.231, 4.245 and 4.253 ms P99.9. Maxima were still 41–42 ms. The full file matched its generated contents on readback. A separate `-b1024K -s -o8` run reached 274.59 MiB/s but P99.9 remained 144.677 ms.

Earlier unassisted trials on other images saw intermittent ~200 ms stalls. File placement, caching, timing, port, and workload varied. These observations do not establish the cause, guarantee an improvement, or measure game startup with this patch. For a controlled follow-up, compare off/on/off with the same dedicated disk, connection and conditions using the per-disk control. Disconnect cleanly if changing the container environment instead. Include split images, more initiators and networks, CPU and traffic cost, and long sequential reads. Never repurpose a live client volume for this test.

### Game I/O trial 1: intermittent read stalls

**Decision: recommend the existing 1 ms read pulse on this fixture.** No change to the product default or any production disk. From 2026-12-18T03:31:03Z to 2026-12-18T04:03:46Z, use the isolated Windows/Unraid session on port 3261, 8 GiB single RAW, Windows read-only, BBR and the same allocated 5 GiB file. On the same connected lab target switch only `read_pulse` (A off, B on). Restore on after each A and verify at the end.

One synchronous, unbuffered Windows reader, QD1, random 4 KiB-aligned offsets. Each run warms for 1 s, then times `ReadFile` for 57 s. For blocks 1 and 3 run 4 KiB ABBA then 64 KiB BAAB; for blocks 2 and 4 run 64 KiB ABBA then 4 KiB BAAB. Reset Python's `random.Random` for each measured run to 431 + 10 × block + zero-based pair within the four runs. Pool requests by size and mode, not averages of percentiles. Check read lengths and first-block hashes; no new target errors or writes observed.

| KiB | Pulse | Reads | MiB/s | p50 / p99 / p99.9 / max ms | ≥40 ms (per 100k) | ≥100 ms | CPU ms/MiB |
|---:|:---|---:|---:|:---|---:|---:|---:|
| 4 | off | 2,267,640 | 19.43 | 0.166 / 0.510 / 2.137 / 201.848 | 12 (0.529) | 5 | 9.32 |
| 4 | on | 2,363,939 | 20.25 | 0.163 / 0.437 / 1.673 / 130.853 | 3 (0.127) | 1 | 9.77 |
| 64 | off | 354,684 | 48.57 | 0.419 / 1.875 / 201.472 / 1480.485 | 1,940 (546.966) | 1,256 | 1.52 |
| 64 | on | 1,021,789 | 140.05 | 0.413 / 1.177 / 1.993 / 304.006 | 4 (0.391) | 2 | 1.29 |

At 64 KiB every off run had 225–263 reads ≥40 ms versus 0–2 with pulse. At 4 KiB the events were sparse and CPU per MiB increased about 5%. Container CPU sampling includes warm-up and sampling overhead. TCP retransmitted bytes also differed (off/on: 145,656/3,984 at 4 KiB and 48,384/816 at 64 KiB). These client timings neither isolate the internal cause nor measure game frames. Long stalls remain possible.

### Game I/O trial 1 follow-up: BBR and Reno

**Decision: keep pulse on for both algorithms in subsequent trials.** Do not select one algorithm for all workloads. Same fixture, reader and timing as game I/O trial 1, 2026-12-18T04:24:59Z to 2026-12-18T04:59:39Z. A/B = host BBR off/on, C/D = Reno off/on. Verify the actual socket algorithm with `ss` and the target settings before and after each run. Use orders ABDC, BCAD, CDBA, DACB for 4 KiB and rotate that list by two blocks for 64 KiB. Alternate which size starts. Use seed 900 + block (1–4) for all four arms. Restore host BBR and pulse on; no new target errors.

| KiB | TCP | Pulse | Reads | MiB/s | p99.9 / max ms | ≥8 / ≥40 / ≥100 ms |
|---:|:---|:---|---:|---:|:---|:---|
| 4 | BBR | off | 954,769 | 19.39 | 9.80 / 199.12 | 1366 / 7 / 2 |
| 4 | BBR | on | 1,060,143 | 20.65 | 5.88 / 47.63 | 541 / 2 / 0 |
| 4 | Reno | off | 906,058 | 18.33 | 5.89 / 41.74 | 250 / 1 / 0 |
| 4 | Reno | on | 1,127,706 | 18.94 | 3.11 / 57.35 | 94 / 3 / 0 |
| 64 | BBR | off | 275,553 | 75.52 | 92.06 / 214.66 | 1540 / 378 / 257 |
| 64 | BBR | on | 424,971 | 116.49 | 6.09 / 52.82 | 119 / 1 / 0 |
| 64 | Reno | off | 230,925 | 63.28 | 201.28 / 217.94 | 1018 / 687 / 473 |
| 64 | Reno | on | 454,730 | 124.65 | 7.48 / 75.62 | 422 / 2 / 0 |

A terminal timeout after block 2's 4 KiB A run left all 106,024 latency samples and both server receipts but no precise elapsed time. Include it in latency and counts; exclude that block for all four 4 KiB throughput values. There was a break before D. At 64 KiB pulse reduced stalls on both algorithms. With pulse, BBR had fewer ≥8 ms reads per request at 64 KiB but Reno had fewer at 4 KiB. Rare ≥40 ms events at 4 KiB do not establish a winner.

### Game I/O trial 2: first read after idle

**Decision: no additional idle optimization.** Same read-only session, pulse on, 2026-12-18T05:07:56Z to 2026-12-18T05:42:58Z. For each size and algorithm, run four blocks with 128 warm-up reads each. Shuffle 100 × 10 ms, 50 × 100 ms, 20 × 1 s, 8 × 5 s and 6 × 10 s sleeps per block. Use identical random sequences across algorithms (Python seed 1900 + block); alternate size and algorithm order. Read twice before and twice after each sleep at independent random offsets, QD1. Compare the last pre-sleep read with the first after, excluding sleep and scheduling delay. Each row has 736 pairs. Check socket mode, read lengths and first-block hashes. No new target errors; restored host BBR and pulse on.

| KiB | TCP | Before p50 ms | First p50 / p99 / max ms | Median paired change ms | Next p50 ms |
|---:|:---|---:|:---|---:|---:|
| 4 | BBR | 0.3036 | 0.6555 / 1.6397 / 3.6350 | +0.3285 | 0.3705 |
| 4 | Reno | 0.3051 | 0.6668 / 1.8278 / 3.8576 | +0.3386 | 0.3747 |
| 64 | BBR | 0.6402 | 1.0429 / 2.3045 / 6.6594 | +0.3812 | 0.6831 |
| 64 | Reno | 0.6380 | 1.0599 / 2.5265 / 11.9280 | +0.3962 | 0.6772 |

One first read reached 8 ms and none reached 16 ms. The pooled distribution weights short gaps more heavily. Only 24 pairs per row used a 10 s gap. A pause in the reader does not guarantee an idle network or cold backing storage.

### Game I/O trial 3: bursts

**Decision: no server change.** From 2026-12-18T05:46:33Z to 2026-12-18T05:59:46Z use the trial 2 fixture, settings and block order. For each size and TCP mode, compare eight random reads issued serially by one Windows thread with the same offsets issued by eight threads on separate unbuffered handles. Use Python seed 2100 + block, eight warm-up pairs then 400 measured pairs per block. Alternate which arm goes first, wait 50 ms before each release and time release to last completion separately from individual `ReadFile` calls. Each row covers 1,600 batches per arm. Pulse on, host BBR restored, first-block hashes stable and no new target errors.

| KiB | TCP | Batch p50 ms, serial / concurrent | Batch p99 ms | Individual p99 ms | Batches ≥16 ms |
|---:|:---|:---|:---|:---|:---|
| 4 | BBR | 3.06 / 1.70 | 7.92 / 4.43 | 1.21 / 2.40 | 1 / 2 |
| 4 | Reno | 3.11 / 1.78 | 9.02 / 6.63 | 1.36 / 2.49 | 2 / 4 |
| 64 | BBR | 6.27 / 3.39 | 23.76 / 25.34 | 1.61 / 3.90 | 25 / 29 |
| 64 | Reno | 6.07 / 3.39 | 10.10 / 9.10 | 1.59 / 4.35 | 1 / 7 |

Concurrency reduced median batch time but raised individual read p99. All 54 BBR 64 KiB batches ≥16 ms occurred in the last block. In the 129.94 ms batch the slowest `ReadFile` took only 3.58 ms. Batch time includes client scheduling and dispatch; do not attribute the full delay to storage or infer a general TCP winner.

### Game I/O trial 4: concurrent writes and flushes

**Decision: investigate flush overlap, preserve durability.** From 2026-12-18T06:04:24Z to 2026-12-18T06:11:50Z use the same disposable NTFS fixture, pulse on. Only for this trial, enable Windows writes during each of four blocks. Preallocate a new 64 MiB delete-on-close scratch file by writing its entire length. Never write the read fixture. Verify its full SHA-256 before and after each block, scratch removal, Windows read-only restoration, host BBR restoration and no new target errors.

Per arm and block, issue 6,000 synchronous unbuffered 64 KiB random reads (seed 2500 + block). Submit one unbuffered 64 KiB write to a separate worker every 99, 19 or 9 reads starting at zero. Burst substitutes 1 MiB every 99 reads. Flush adds `FlushFileBuffers` to every 1% write. Rotate workload order, reverse between algorithms and start with BBR, Reno, Reno, BBR respectively. Ratios count application requests, not bytes; some background writes occurred even without an application writer.

| Workload | Read p99.9 ms, BBR / Reno | Reads ≥16 ms, BBR / Reno | Max read ms, BBR / Reno |
|:---|:---|:---|:---|
| No writer | 2.82 / 2.23 | 0 / 1 | 8.68 / 24.07 |
| 1% | 3.11 / 2.67 | 1 / 1 | 175.44 / 21.75 |
| 5% | 3.04 / 2.33 | 7 / 2 | 140.78 / 200.47 |
| 10% | 4.42 / 2.89 | 5 / 3 | 202.42 / 202.26 |
| Burst | 5.03 / 4.04 | 14 / 3 | 201.93 / 65.75 |
| 1% + flush | 4.73 / 7.96 | 15 / 11 | 204.82 / 209.75 |

All 26 reads ≥16 ms in the flush arms overlapped a flush on the client clock. Across 244 flushes per algorithm, flush p99 was 101.82 / 80.90 ms and maximum 1584.87 / 1575.23 ms. This does not separate Windows scheduling, target ordering and backing storage costs or prove a game freeze. Do not bypass flushes.

### Game I/O trial 5: page-cache misses

**Decision: no extra cache on this evidence.** Same read-only SSD fixture with pulse on, 2026-12-18T06:17:51Z to 2026-12-18T06:26:30Z. Before each arm request eviction only for the isolated RAW file (`dd iflag=nocache count=0` with that file as input). `fincore` showed zero resident bytes after every eviction. Never drop host caches. For each of four blocks sample 8,192 distinct 512 KiB slots in the 5 GiB file (Python seed 3200 + block), offset 64 KiB into each. Prime all, alternating or no offsets, then time the same random sequence at QD1. Rotate order and reverse between algorithms. Each row covers 32,768 reads per cache condition.

| KiB | TCP | p50 ms, warm / half / cold | p99.9 ms, warm / half / cold | Reads ≥16 ms, warm / half / cold |
|---:|:---|:---|:---|:---|
| 4 | BBR | 0.1447 / 0.2611 / 0.3092 | 0.6704 / 1.0723 / 1.2309 | 0 / 0 / 0 |
| 4 | Reno | 0.1385 / 0.2604 / 0.3122 | 0.8370 / 1.1110 / 1.2239 | 0 / 0 / 0 |
| 64 | BBR | 0.4285 / 0.7323 / 0.8622 | 1.2643 / 1.8867 / 2.1800 | 0 / 0 / 0 |
| 64 | Reno | 0.4260 / 0.7322 / 0.8552 | 1.3112 / 1.7714 / 1.9963 | 0 / 1 / 0 |

TGT process `read_bytes` increased by 0 / 16 / 32 MiB per 4 KiB run and 0 / 256 / 512 MiB per 64 KiB run. The lone ≥16 ms read took 44.97 ms. This compares Linux file-cache residency, not a working set exceeding RAM, device cache eviction or HDD behavior. Restore host BBR, rewarm the file, verify full SHA-256 and check for new errors (none).

### Game I/O trial 6: small files and packed reads

**Decision: retain the current implementation.** From 2026-12-18T06:47:51Z to 2026-12-18T06:51:01Z compare 2,048 separate files on the lab disk with the same bytes at 256 KiB strides in the existing file and a temporary 512 MiB local NVMe copy. Use the repeating size sequence 4, 16, 32, 64, 128, 256 KiB or read just the first 4 KiB. Shuffle indices with Python seed 3800 + block; use the same order and check every payload hash outside timing. Windows unbuffered QD1, pulse on. Keep the packed handle open; open and close each separate file per access. Sum timed calls including seeks and, for separate files, open and close. These are not frame or wall-clock load times.

**First access:** the first 4 KiB separate-file pass took 10,496.90 ms including 819.63 ms in `ReadFile`. Ten accesses reached 16 ms and the maximum was 142.84 ms; no individual `ReadFile` exceeded 2.52 ms. The target completed 4,986 reads versus 2,048 on subsequent separate-file passes. BBR happened to run first. No equivalent fresh Reno pass was measured. File metadata, client scheduling and other first-access costs were not isolated.

Separate block 1 from the repeated comparison for all arms. Median summed time in ms for blocks 2–4, 2,048 accesses per run:

| Read size | Local packed | BBR packed | BBR separate | Reno packed | Reno separate |
|:---|---:|---:|---:|---:|---:|
| 4 KiB | 119.35 | 322.59 | 477.02 | 318.77 | 485.60 |
| Mixed | 216.16 | 1023.62 | 1218.11 | 1038.26 | 1227.35 |

Only setup and removal used a writable lab disk. The timed passes ran read-only. Remove only the created fixtures, verify the original 5 GiB SHA-256 and restore Windows read-only, host BBR and pulse on. No new target errors.

### Game I/O conclusions

On this Windows/Unraid SSD fixture, recommend the existing 1 ms pulse with either BBR or Reno. There is no consistent TCP winner. Keep the product defaults and flush semantics unchanged. Prioritize tracing reads that overlap flushes and the time outside `ReadFile` on first file access. The next discriminating check is to correlate game frame times with file open, read and flush intervals on the same client clock and compare the same scene on local storage. These synthetic tests do not establish the cause of an in-game freeze, validate HDDs or simulate a working set larger than RAM.

## beta.4 trial 1: ACK after a matching probe reply

**2026-12-17T09:06:18Z to 2026-12-17T09:16:46Z, isolated experiment, not a release benchmark.** Windows 11 build 26300, 2.5 GbE via Hyper-V, Unraid kernel 6.18.64, BBR, one CHAP session, one 8 GiB RAW SSD fixture and a 5 GiB allocated file. The trial image used the beta.3 source archive and matching TGT patch and headers. Keep read pulse on (1 ms), the 10 s probe and 3-miss policy fixed. A used the default TCP ACK behavior. Only B requested Linux `TCP_QUICKACK` on receipt of a matching outstanding probe reply. A container-local switch selected the mode without reconnecting. Both arms timestamped the reply and next positive socket read with a monotonic clock; the diagnostic logging and switch are not product changes.

Use one synchronous Windows reader, unbuffered, QD1, deterministic 4 KiB-aligned random offsets, one second warm-up and 42 s measured per run. Measure `ReadFile` only for latency, including all completed reads for throughput. Check short reads and compare the first block before and after each run. This is not DiskSpd; do not compare absolute rates across harnesses. Stalls count individual reads taking at least 40 ms. CPU seconds (container) and TCP bytes sent (server socket) include warm-up and sampling edges; they are not wire or per-request costs. Each row reports its own percentiles.

| Start UTC (2026-12-17) | KiB | Mode | Reads | Stalls | MiB/s | p99 / p99.9 / max (ms) | CPU s | TCP MiB | Retransmitted B |
| --- | ---: | --- | ---: | ---: | ---: | --- | ---: | ---: | ---: |
| 09:06:18Z | 4 | A | 147953 | 3 | 13.76 | 0.571 / 1.612 / 41.787 | 9.23 | 602.07 | 48 |
| 09:07:03Z | 4 | B | 182904 | 0 | 17.01 | 0.451 / 0.658 / 8.859 | 9.81 | 740.65 | 48 |
| 09:07:48Z | 4 | B | 192173 | 0 | 17.87 | 0.383 / 0.562 / 4.716 | 10.01 | 777.01 | 0 |
| 09:08:34Z | 4 | A | 165050 | 2 | 15.35 | 0.480 / 0.810 / 41.340 | 8.53 | 668.10 | 0 |
| 09:09:32Z | 64 | A | 74030 | 3 | 110.16 | 1.551 / 4.580 / 41.834 | 7.29 | 4710.16 | 48 |
| 09:10:17Z | 64 | B | 49747 | 28 | 74.01 | 15.233 / 35.674 / 71.715 | 4.55 | 3245.96 | 5568 |
| 09:11:03Z | 64 | B | 46031 | 14 | 68.47 | 16.783 / 32.869 / 68.038 | 4.28 | 2969.17 | 8256 |
| 09:11:48Z | 64 | A | 44503 | 51 | 66.21 | 17.898 / 40.807 / 123.048 | 4.13 | 2888.34 | 6432 |
| 09:13:35Z | 64 | B | 80428 | 10 | 119.68 | 1.243 / 21.719 / 66.065 | 6.48 | 5170.05 | 1680 |
| 09:14:23Z | 64 | A | 68623 | 34 | 102.07 | 1.312 / 31.763 / 85.635 | 5.65 | 4433.67 | 2592 |
| 09:15:15Z | 64 | A | 90793 | 5 | 135.11 | 1.088 / 1.511 / 41.582 | 7.06 | 5778.52 | 720 |
| 09:16:03Z | 64 | B | 93991 | 0 | 139.87 | 1.053 / 1.354 / 8.537 | 7.34 | 6014.57 | 48 |

**Interpretation.** At 4 KiB, A had 5/313003 stalls (1.60 per 100,000), B 0/375077. At 64 KiB, A had 93/277949 (33.46 per 100,000), B 52/270197 (19.25). The second 64 KiB block reversed the order because retransmissions and latency changed substantially within the first block. Neither throughput nor general tail improvements are established across conditions. The reverse block had no observed adapter discards; adapter and socket bytes use different accounting and sampling windows.

As a post-hoc diagnostic, exclude one second at either edge and compare probe-reply-to-next-receive gaps of 40–42 ms. A had 18/24 (5/8 small, 13/16 large), B 0/24. All 18 aligned with client stalls allowing for an approximately 0.10–0.11 s difference between host clocks. This supports a probe-related delay, not proof of the exact Windows TCP mechanism or a fix for unrelated stalls. No failed ACK requests were logged. The earlier instrumented server saw no internal 20 ms overruns while reproducing the periodic stalls. This measurement does not separate worker queue from backing I/O or independently bound instrumentation cost. No packet capture, forced disconnect or host TCP changes. A was restored after measurement.

**Decision: adopt only the matching-reply ACK hint.** Do not change the probe schedule, read pulse or default congestion policy. The production callback receives the originating connection instead of searching by tag across sockets. No diagnostic switch or added traffic generator ships. On Docker Desktop Linux, the loopback wire test above exercises two matching replies with intervening verified reads and then an expired tag; the connection must time out on the unanswered probe. A focused check of the patched callback with a simulated socket verified that wrong-connection, stale, reserved and duplicate replies do not request quick ACKs and a rejected hint still clears the outstanding count. Engine smoke and API checks with both read pulse defaults passed. These checks exercise the shipping code, not a second hardware performance run.

## beta.4 trial 3: Data-In sizing

**Decision: reject the 32 KiB cap.** Unraid had only Reno and BBR available and allowed; trial 2 (CUBIC) was deferred. Use `eb8f7de` with BBR and 1 ms read pulse on the dedicated Windows / Unraid fixture above. The instrumented sender observed a 65,536-byte send limit and a 262,144-byte burst limit, not the target's 8 KiB receive default. A used the negotiated limit. B additionally capped each Data-In at 32 KiB. Change only this cap between runs, preserving the session within each block. Count Data-In PDUs at construction, not via the target's zero-valued Data-In statistic. DiskSpd 2.3: one thread, read only, unbuffered, 1 s warm-up, 25 s per run; `-r4K -o1` at 64 and 128 KiB, `-s -o8` at 1 MiB. The 1 MiB client workload generated multiple SCSI requests per operation. Counts below are per TGT data transfer, not per Windows read.

| UTC on 2026-12-17 | KiB | Mode | Reads | MiB/s | p99.9 ms | PDUs | CPU s | TCP MiB |
| --- | ---: | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 10:11:59Z | 128 | B | 34391 | 171.95 | 3.238 | 4 | 4.66 | 4473.96 |
| 10:12:29Z | 128 | A | 36036 | 180.18 | 2.883 | 2 | 4.16 | 4684.34 |
| 10:12:58Z | 128 | A | 36486 | 182.43 | 2.670 | 2 | 4.20 | 4749.13 |
| 10:13:28Z | 128 | B | 35787 | 178.93 | 2.795 | 4 | 4.83 | 4623.17 |
| 10:30:54Z | 64 | A | 55215 | 138.03 | 1.498 | 1 | 4.52 | 3593.11 |
| 10:31:26Z | 64 | B | 55445 | 138.61 | 1.477 | 2 | 5.19 | 3613.20 |
| 10:31:58Z | 64 | B | 55283 | 138.20 | 1.699 | 2 | 5.07 | 3604.43 |
| 10:32:31Z | 64 | A | 56851 | 142.13 | 1.246 | 1 | 4.49 | 3695.67 |
| 10:33:02Z | 1024 | A | 6830 | 273.18 | 142.705 | 4 | 8.89 | 7125.22 |
| 10:33:34Z | 1024 | B | 6862 | 274.48 | 147.951 | 8 | 9.05 | 7108.40 |
| 10:34:05Z | 1024 | B | 6879 | 275.15 | 154.624 | 8 | 9.87 | 7174.49 |
| 10:34:37Z | 1024 | A | 6799 | 271.95 | 161.780 | 4 | 8.19 | 7088.19 |

Unstable 64 KiB and sequential blocks were excluded after physical link interruptions and retransmission spikes. Repeat those blocks only after verifying 2.5 GbE and the new session. No new target errors in retained runs. Smaller PDUs doubled packetization work at the iSCSI layer and increased measured CPU time per payload MiB by roughly 10–18%. The sequential throughput difference was under 1%. The read benchmark did not independently verify every byte or DataSN. No product change; restore the negotiated limit.

## beta.4 trial 4: TGT I/O completion notification

**Decision: reject the eventfd variant.** Same isolated 2.5 GbE fixture, baseline `eb8f7de`, 16 workers, unchanged negotiated Data-In sizing, pulse enabled and BBR. With the same DiskSpd settings and sampling edges as trial 3, switch only the notifier on the same session: A signals SIGUSR2 to signalfd; B writes to eventfd, retaining signalfd for failures. Both arms timestamp submission, worker start/end, backing read and main-loop completion. Wake is the mean worker-end to completion-processing interval, not pure system call cost. Backing time includes page-cache hits. Per-run p99 and p99.9 are client latencies.

| UTC on 2026-12-17 | KiB / QD | Mode | Reads | MiB/s | p99 / p99.9 ms | Wake µs | CPU s | TCP MiB |
| --- | --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 10:41:51Z | 4 / 1 | A | 105823 | 16.53 | 0.510 / 1.707 | 8.07 | 5.76 | 435.1 |
| 10:42:26Z | 4 / 1 | B | 114711 | 17.92 | 0.545 / 2.002 | 5.20 | 5.64 | 472.9 |
| 10:43:02Z | 4 / 1 | B | 112724 | 17.61 | 0.490 / 1.596 | 5.31 | 5.76 | 463.6 |
| 10:43:38Z | 4 / 1 | A | 114636 | 17.91 | 0.532 / 1.729 | 7.72 | 6.11 | 473.0 |
| 10:44:14Z | 4 / 4 | B | 316244 | 49.41 | 0.714 / 11.040 | 5.66 | 12.80 | 1310.0 |
| 10:44:51Z | 4 / 4 | A | 318662 | 49.79 | 1.212 / 10.321 | 8.10 | 14.51 | 1307.3 |
| 10:45:27Z | 4 / 4 | A | 349416 | 54.59 | 1.059 / 10.475 | 8.59 | 15.92 | 1442.1 |
| 10:46:03Z | 4 / 4 | B | 378187 | 59.09 | 0.709 / 10.475 | 6.20 | 15.46 | 1556.1 |
| 10:46:38Z | 64 / 1 | A | 52400 | 131.00 | 1.271 / 2.126 | 8.89 | 4.28 | 3417.5 |
| 10:47:14Z | 64 / 1 | B | 54103 | 135.25 | 1.179 / 2.207 | 5.89 | 4.16 | 3521.1 |
| 10:47:50Z | 64 / 1 | B | 54413 | 136.03 | 1.195 / 2.428 | 5.93 | 4.22 | 3525.5 |
| 10:48:25Z | 64 / 1 | A | 54538 | 136.34 | 1.172 / 2.528 | 8.72 | 4.36 | 3551.1 |
| 10:49:38Z | 1024 / 8 | B | 6835 | 273.39 | 45.240 / 120.294 | 140.87 | 9.65 | 7119.2 |
| 10:50:14Z | 1024 / 8 | A | 6841 | 273.63 | 45.324 / 120.338 | 157.88 | 10.09 | 7122.2 |
| 10:50:49Z | 1024 / 8 | A | 6818 | 272.72 | 44.629 / 155.752 | 143.89 | 9.45 | 7110.2 |
| 10:51:25Z | 1024 / 8 | B | 6790 | 271.60 | 44.667 / 150.288 | 135.07 | 8.86 | 7075.2 |

At 4 KiB QD1, weighted means in µs for A → B were queue 21.23 → 19.75, worker 2.96 → 2.77 (including backing read 2.73 → 2.55), completion 7.89 → 5.26. CPU time per payload MiB fell 4–11% depending on workload, but throughput gains were below 4% and both 4 KiB workloads had higher mean run p99.9. No new target errors or failed eventfd notifications. Full unbuffered 5 GiB read SHA-256 matched between A and B. The rejected branch was not qualified for writes, faults or durability. No changes to the product I/O path.

**Integrated baseline check.** Rebuilt the lab TGT from the pinned archive with the `eb8f7de` patch verified by SHA-256, without the test instrumentation or switches. Restored the same read-only Windows fixture and confirmed signalfd, 16 workers, BBR, 1 ms read pulse, original probe settings and unchanged target error count. Reused the trial 1 reader for 42 s per workload, not as a new crossover. At 2026-12-17T10:58:16Z 4 KiB QD1 had 0/223735 reads ≥40 ms, p99.9 0.7655 ms and max 7.9306 ms. At 2026-12-17T10:59:04Z 64 KiB QD1 had 1/95183 reads ≥40 ms, p99.9 1.3359 ms and max 185.6299 ms. Neither run had a 40–42 ms read. The isolated longer stall is unexplained. This does not certify a release or establish a general latency guarantee.

## beta.4 trial 5: Immediate reads

**Decision: adopt only ordinary 4 KiB reads on single RAW files after the [queue fix](#queued-responses-after-nop-out) and repeat comparison below.** The instrumented comparison used `eb8f7de` on the same read-only Windows fixture (Btrfs backing, 2.5 GbE, BBR, read pulse 1 ms, probes 10/3, 16 workers). A queued reads. B tried one `preadv2(RWF_NOWAIT)` for ordinary single-file reads up to 64 KiB, queuing the complete command unless all bytes were available. DiskSpd settings as in trial 3, with QD as listed. Retain complete crossover blocks only; an earlier sequential block lost a post-run Windows identity check to a timeout. No change of connection between retained blocks. TCP bytes and container CPU include warm-up and sampling overhead. Percentiles are per run.

| UTC on 2026-12-17 | KiB / QD | Mode | Reads | MiB/s | p50 / p99 / p99.9 / max ms | CPU s | TCP MiB |
| --- | --- | --- | ---: | ---: | --- | ---: | ---: |
| 11:18:06Z | 4 / 1 | A | 130482 | 20.39 | 0.188/0.291/0.509/4.526 | 6.91 | 538.3 |
| 11:18:37Z | 4 / 1 | B | 165306 | 25.83 | 0.147/0.226/0.317/3.723 | 5.73 | 680.6 |
| 11:19:09Z | 4 / 1 | B | 165539 | 25.87 | 0.148/0.223/0.302/5.14 | 5.89 | 680.0 |
| 11:19:41Z | 4 / 1 | A | 139703 | 21.83 | 0.175/0.261/0.34/4.017 | 7.33 | 575.2 |
| 11:20:13Z | 4 / 4 | B | 509532 | 79.61 | 0.183/0.343/0.51/18.75 | 16.34 | 2101.2 |
| 11:20:45Z | 4 / 4 | A | 464511 | 72.58 | 0.198/0.391/0.674/18.669 | 22.00 | 1915.9 |
| 11:21:19Z | 4 / 4 | A | 355875 | 55.61 | 0.212/1.202/10.354/37.829 | 15.59 | 1461.1 |
| 11:21:56Z | 4 / 4 | B | 395264 | 61.76 | 0.196/0.722/10.568/19.612 | 13.39 | 1618.9 |
| 11:22:32Z | 64 / 1 | A | 51610 | 129.02 | 0.433/1.41/3.721/22.753 | 4.31 | 3350.2 |
| 11:23:09Z | 64 / 1 | B | 58164 | 145.41 | 0.382/1.264/3.835/21.666 | 3.37 | 3784.9 |
| 11:23:45Z | 64 / 1 | B | 56191 | 140.48 | 0.389/1.5/3.819/18.995 | 3.41 | 3647.7 |
| 11:24:21Z | 64 / 1 | A | 38382 | 95.95 | 0.468/3.662/6.542/12.627 | 3.41 | 2495.7 |
| 11:28:09Z | 1024 / 8 | B | 6795 | 271.79 | 28.302/44.865/121.419/145.354 | 8.93 | 7068.2 |
| 11:28:44Z | 1024 / 8 | A | 6826 | 273.04 | 28.302/44.923/123.18/145.575 | 8.05 | 7106.2 |
| 11:29:19Z | 1024 / 8 | A | 6795 | 271.80 | 28.304/45.569/143.989/147.144 | 8.65 | 7079.2 |
| 11:29:54Z | 1024 / 8 | B | 6715 | 268.59 | 28.302/45.999/150.296/180.441 | 8.62 | 6963.1 |
| 11:30:29Z | 64 / 1 | B | 53758 | 134.39 | 0.42/1.455/3.131/15.339 | 3.21 | 3502.5 |
| 11:31:10Z | 64 / 1 | A | 52450 | 131.12 | 0.43/1.396/3.402/20.307 | 4.43 | 3421.3 |
| 11:31:45Z | 64 / 1 | A | 51332 | 128.33 | 0.464/1.057/1.98/10.277 | 4.17 | 3340.2 |
| 11:32:27Z | 64 / 1 | B | 50251 | 125.63 | 0.435/1.435/5.531/10.16 | 3.05 | 3287.3 |
| 11:33:17Z | 4 / 1 | B | 113279 | 17.70 | 0.194/0.72/1.641/5.926 | 4.11 | 463.4 |
| 11:33:51Z | 4 / 1 | A | 101048 | 15.79 | 0.239/0.428/0.848/12.916 | 5.69 | 415.2 |
| 11:34:24Z | 4 / 1 | A | 69715 | 10.89 | 0.211/0.324/0.437/10000.372 | 4.02 | 293.6 |
| 11:34:56Z | 4 / 1 | B | 78192 | 12.22 | 0.168/0.263/0.375/10000.271 | 2.97 | 330.3 |

Of 1,713,780 attempts in the warm random B runs, 1,713,466 succeeded, 304 returned EAGAIN and 10 returned short. The sequential B runs saw only one eligible request each. No new target errors. Unbuffered 64 KiB reads of the full 5 GiB matched by SHA-256 between arms. At 4 KiB QD1 mean throughput rose 22.5% and 12.1% in the two blocks, but mean run p99.9 worsened overall. The 64 KiB throughput gain did not repeat consistently. The two roughly 10 s stalls in the last block occurred in opposite arms without increased TCP retransmission counters in those runs. Do not infer causality or cold-cache performance.

**4 KiB-only candidate.** Check the actual backend binding, full/short/failed reads and eligibility against the pinned source, not just successful wire responses:

```sh
docker build --target tgt-build -t tgtdock:nowait-check .
docker run --rm -i --network=none --cap-drop=ALL --read-only --user 99:100 --tmpfs /tmp:exec,uid=99,gid=100,size=64m tgtdock:nowait-check sh -c 'cd /tgt/usr && cc -D_FILE_OFFSET_BITS=64 -D_GNU_SOURCE -O2 -ffunction-sections -fdata-sections -Wl,--gc-sections,--wrap=preadv64v2 -I. -x c - -o /tmp/check && /tmp/check' < docker/nowait-test.c
```

The focused test, mixed outstanding READ(10)/READ(16) wire cases, engine smoke and API checks with both pulse defaults passed. The uninstrumented candidate reached 22.13 MiB/s over 237,960 random 4 KiB QD1 reads starting 2026-12-17T11:50:20Z (42 s, p99.9 1.9076 ms, max 21.392 ms). The full 4 KiB file verification stopped at the 2 s guard. A segmented check also stopped: a read returned after 10,000.199 ms at 2026-12-17T11:55:10.308140Z. Target errors and TCP retransmitted bytes did not increase in that segment. This interrupted check did not produce a full-file hash. The [queue diagnosis](#queued-responses-after-nop-out) reproduced the same failure independently of the optimization.

**Decisive comparison on `1be1f95`.** Same settings, now with the queue fix on both arms and a 4 KiB-only candidate. Of 1,825,388 B attempts, 1,825,149 completed directly and 239 returned EAGAIN. All 3,290,964 measured reads completed with no new target errors. Throughput rose 17.3% at QD1 and 11.9% at QD4. Mean run p99.9 fell 10.2% and 13.5%, respectively. CPU time per payload MiB fell 30.7% and 29.2%. These results are specific to this warm fixture.

| UTC on 2026-12-17 | QD | Mode | Reads | MiB/s | p50 / p99 / p99.9 / max ms | CPU s | TCP MiB |
| --- | ---: | --- | ---: | ---: | --- | ---: | ---: |
| 13:12:51Z | 1 | A | 142720 | 22.30 | 0.167/0.335/0.727/6.519 | 7.24 | 587.8 |
| 13:13:23Z | 1 | B | 166522 | 26.02 | 0.143/0.302/0.675/5.628 | 6.26 | 685.5 |
| 13:13:55Z | 1 | B | 166572 | 26.03 | 0.140/0.303/0.693/7.993 | 5.81 | 684.1 |
| 13:14:27Z | 1 | A | 141598 | 22.12 | 0.168/0.335/0.726/13.294 | 7.40 | 581.7 |
| 13:14:58Z | 4 | B | 546201 | 85.34 | 0.170/0.364/0.628/18.223 | 17.68 | 2253.6 |
| 13:15:30Z | 4 | A | 477494 | 74.61 | 0.192/0.403/0.785/18.873 | 21.99 | 1971.0 |
| 13:16:02Z | 4 | A | 494492 | 77.26 | 0.185/0.392/0.700/19.063 | 21.67 | 2019.4 |
| 13:16:34Z | 4 | B | 541475 | 84.60 | 0.170/0.378/0.657/19.221 | 17.11 | 2234.6 |
| 13:17:06Z | 1 | B | 163955 | 25.62 | 0.143/0.299/0.660/3.487 | 5.63 | 666.9 |
| 13:17:38Z | 1 | A | 140054 | 21.88 | 0.168/0.361/0.751/11.336 | 7.30 | 574.6 |
| 13:18:09Z | 1 | A | 142215 | 22.22 | 0.166/0.357/0.756/6.040 | 7.36 | 583.8 |
| 13:18:41Z | 1 | B | 167666 | 26.20 | 0.141/0.294/0.631/7.635 | 6.07 | 689.4 |

Final uninstrumented check from 2026-12-17T13:20:03Z to 2026-12-17T13:23:37Z: 1,310,720 unbuffered sequential 4 KiB reads matched the reference SHA-256 with no new target errors, no reads ≥40 ms and a 27.116 ms maximum. Combined Docker engine, wire and both API configurations passed. Linux tests: 21 passed, 1 ignored; Clippy clean.

## Queued responses after NOP-Out

On 2026-12-17T12:24:24.000095Z the isolated target received a NOP-Out. A SCSI request arrived 4 µs later and completed in 2 µs, but transmission did not start until 2026-12-17T12:24:34.000156Z, just before the next probe went out. Four snapshots during the stall showed no pending backing reads, empty kernel socket queues and unchanged retransmission counts. These intervals use one server clock. The client measured 10.000390 s. While handling a reserved-ITT NOP-Out, `iscsi_task_tx_start` took its no-data branch even with another response on `tx_clist`. The old branch disabled EPOLLOUT until another event re-enabled it.

Reproduce without storage I/O by sending a matching probe reply and TEST UNIT READY together, pulse disabled, in the isolated loopback wire test. With a one-second probe interval, three trials each on `eb8f7de` and the 4 KiB candidate took 999.76–999.97 ms before the fix. The regression test requires the response well before the next probe and still checks stale-tag expiry. Keep the existing write interest while queued responses remain. Do not change probe frequency, session timeout, ACK policy or the worker path.

The isolated queue-only fix reduced those three loopback waits to 0.06, 0.07 and 0.07 ms. Engine, wire and both API configurations passed. On the dedicated Windows/Unraid lab from 2026-12-17T13:01:37Z to 2026-12-17T13:05:48Z, 1,310,720 unbuffered sequential 4 KiB reads matched the 5 GiB reference SHA-256, with no new target errors, max 32.519 ms and no reads ≥40 ms. This does not rule out other causes of stalls.

## beta.4 trial 6: Bounded worker polling

**Decision: reject.** Use `6530972` in both arms on the dedicated Windows/Unraid fixture with 16 workers, unchanged network and the same DiskSpd settings as trial 5. A uses normal condition waits. In B, after completing a read, at most one worker per LUN polls for up to 500 µs before sleeping. The queue lock protects the handoff. An atomic notification wakes the polling worker, and additional requests can still signal sleeping workers. The adopted direct 4 KiB path bypasses this queue on a hit. Timestamp queue admission and worker pickup in both arms. Alternate blocks on a single connection. Values below include individual client percentiles and container CPU/TCP sampling across the 1 s warm-up and 25 s test.

| UTC on 2026-12-17 | KiB / QD | Mode | Reads | MiB/s | p50 / p99 / p99.9 / max ms | CPU s | TCP MiB |
| --- | --- | --- | ---: | ---: | --- | ---: | ---: |
| 13:34:33Z | 8 / 1 | A | 90165 | 28.18 | 0.222/1.415/3.884/22.552 | 5.33 | 743.9 |
| 13:35:10Z | 8 / 1 | B | 92490 | 28.90 | 0.199/1.664/4.455/11.686 | 26.01 | 755.0 |
| 13:35:46Z | 8 / 1 | B | 90027 | 28.13 | 0.202/1.796/4.712/13.651 | 25.63 | 741.3 |
| 13:36:22Z | 8 / 1 | A | 104389 | 32.62 | 0.203/1.141/2.798/20.221 | 5.91 | 844.8 |
| 13:36:58Z | 64 / 1 | B | 51534 | 128.84 | 0.437/1.327/2.459/6.057 | 26.93 | 3352.0 |
| 13:37:34Z | 64 / 1 | A | 49521 | 123.80 | 0.467/1.278/2.197/9.534 | 3.98 | 3218.1 |
| 13:38:10Z | 64 / 1 | A | 52242 | 130.61 | 0.443/1.144/1.994/10.687 | 4.20 | 3391.4 |
| 13:38:42Z | 64 / 1 | B | 61520 | 153.80 | 0.390/0.829/1.240/7.105 | 28.88 | 4002.0 |
| 13:39:15Z | 64 / 4 | A | 110320 | 275.80 | 0.884/1.323/4.647/43.601 | 8.60 | 7179.3 |
| 13:39:48Z | 64 / 4 | B | 110792 | 276.98 | 0.884/1.262/4.674/24.491 | 32.10 | 7160.2 |
| 13:40:20Z | 64 / 4 | B | 110551 | 276.37 | 0.884/1.331/4.759/21.794 | 32.69 | 7191.6 |
| 13:40:52Z | 64 / 4 | A | 110750 | 276.87 | 0.884/1.301/4.549/26.988 | 8.91 | 7209.3 |
| 13:41:38Z | 8 / 1 | B | 124758 | 38.99 | 0.185/0.370/1.212/2.518 | 30.80 | 1020.8 |
| 13:42:10Z | 8 / 1 | A | 117877 | 36.84 | 0.200/0.379/1.188/4.003 | 6.67 | 960.2 |
| 13:42:43Z | 8 / 1 | A | 114494 | 35.78 | 0.206/0.397/1.186/3.729 | 6.32 | 933.4 |
| 13:43:15Z | 8 / 1 | B | 135736 | 42.42 | 0.168/0.426/1.200/8.555 | 31.08 | 1109.6 |
| 13:43:47Z | 64 / 1 | A | 56025 | 140.06 | 0.426/1.184/1.391/9.872 | 4.61 | 3646.1 |
| 13:44:19Z | 64 / 1 | B | 61990 | 154.97 | 0.384/1.158/1.377/7.126 | 28.68 | 4032.4 |
| 13:44:50Z | 64 / 1 | B | 62763 | 156.90 | 0.382/1.126/1.234/6.413 | 28.69 | 4061.3 |
| 13:45:22Z | 64 / 1 | A | 58555 | 146.38 | 0.412/1.111/1.222/4.893 | 4.64 | 3805.4 |
| 13:45:54Z | 4 / 1 | B | 168608 | 26.34 | 0.139/0.289/0.583/5.937 | 5.75 | 692.0 |
| 13:46:25Z | 4 / 1 | A | 169299 | 26.45 | 0.139/0.285/0.651/5.818 | 5.88 | 696.6 |
| 13:46:57Z | 4 / 1 | A | 167071 | 26.10 | 0.143/0.298/0.683/8.892 | 6.37 | 687.6 |
| 13:47:29Z | 4 / 1 | B | 165879 | 25.92 | 0.144/0.300/0.668/18.518 | 6.38 | 681.0 |

Across 2,437,356 measured reads, no new target errors or active pollers remained at run boundaries. Idle snapshots with no worker reads showed 0.167 CPU s in 12.608 s for A and 0.159 in 12.554 s for B. At 64 KiB QD1 weighted mean queue delay fell from 28.04 to 2.22 µs and throughput rose 9.9%, but average CPU rose from roughly 0.17 to 1.09 cores. At QD4 throughput barely changed. At 8 KiB QD1 mean run p99.9 rose 27.9%, with substantial variation between blocks. There was no material 4 KiB throughput gain. Both arms matched the 5 GiB reference SHA-256 with 64 KiB unbuffered reads. Check total completed bytes, not just worker bytes: each worker counter excluded 4096 bytes on this fixture. No product change.

## TCP congestion control

Run the engine, wire and API tests below on disposable loopback storage. Check the server end with `ss -Htin 'sport = :3260'` in the API test container before and after each change. Require the same client port and the selected algorithm, a restored override on a fresh login, and no change to the host default. Test unavailable overrides, legacy records, and moving a configuration to a host without its saved algorithm. With two clients on distinct targets, change only one and check both sockets. Verify both languages in the disk panel, including a disabled saved choice with its fallback. The test image includes `ss`; the runtime does not require it.

**2026-12-17T03:51:45Z to 2026-12-17T04:33:19Z — isolated Windows 11 / Unraid 6.18.64 kernel trial.** The same 8 GiB RAW disk and verified 5 GiB file were reused. The two instrumented builds required one reconnect between measurement series, not between settings within each series. DiskSpd 2.3 used unbuffered read-only I/O with one thread. The host used BBR; only the trial socket changed. No helper ping. These are measurements of the experimental builds, not a deployment of the release image.

| Workload | Compared settings | Throughput (MiB/s) | P99.9 (ms) |
| --- | --- | ---: | ---: |
| 64 KiB random QD1, BBR, 15 s each | 4 ms → 1 ms pulse | 133.15 → 145.34 | 4.232 → 1.280 |
| 4 KiB random QD1, 1 ms pulse, three 10–12 s runs each | BBR → Reno | 22.72 → 21.55 | 0.547 → 1.094 |
| 1 MiB sequential QD8, 1 ms pulse, two alternating 25 s runs each | BBR → Reno | 274.70 → 279.25 | 144.693 → 43.870 |

Repeated values are arithmetic means of the individual run statistics, not pooled percentiles. During a separate 30 s BBR run, three intervals about 10 s apart had a four-segment congestion window and ~48–54 MiB/s of acknowledged data, consistent with [Linux 6.18 BBR ProbeRTT](https://kernel.googlesource.com/pub/scm/linux/kernel/git/torvalds/linux/+/refs/tags/v6.18/net/ipv4/tcp_bbr.c). No consistent benefit from replacing `TCP_CORK` with immediate sends or `MSG_MORE`. A trial adaptive timer over-sent hints on 128 KiB reads and was not retained. The 1 ms timer did not eliminate every ~41 ms outlier. Do not infer game startup time, other networks or a universally faster algorithm from these results.

## Local capacity and reserve checks

Build the API test stage below. Never fill a host mount or Docker volume. The first command fills only a verified, capped 160 MiB tmpfs; the second uses a new anonymous volume for a bounded 16 MiB allocation and never fills it. Both remove their disposable fixtures on exit.

```sh
docker run --rm --network=none --cap-drop=ALL --tmpfs /config:uid=99,gid=100 --tmpfs /disks:uid=99,gid=100,size=160m --tmpfs /disks/extra:uid=99,gid=100,size=160m --entrypoint python3 tgtdock:api-test /capacity-test.py
docker run --rm --network=none --cap-drop=ALL --tmpfs /config:uid=99,gid=100 --volume /disks --entrypoint python3 tgtdock:api-test /capacity-test.py
```

Check both warning and critical recovery thresholds, refusals with overcommit, live I/O on a separate location, full-mount restart, release-only mode, reprobe and replenishment. Reject substitutions, links, nonzero replacement data and interrupted reserve state without truncation. Docker Desktop Linux 29.10.2, Linux 5.15.167.4, UID 99 passed on capped tmpfs and an anonymous ext4 volume. Only tmpfs tested exhaustion. This does not verify other storage implementations or host power loss.

## Local event fault injection

Use the local API test image below and the pinned `tgt-build` stage. Never fill an uncapped mount. The C fixture checks all four operation classes, short transfers, error preservation and a saturated datagram queue. The API fixture checks real failed RAW and split writes, immediate shutdown, counts after restart, redaction, an exclusively locked event database and unaffected reads on another target. It releases the temporary filler while stopped so the normal allocation probe can run. The full API test separately checks engine death and silent session loss.

```sh
docker build --target tgt-build -t tgtdock:events-check .
docker run --rm -i --network=none --cap-drop=ALL --read-only --user 99:100 --tmpfs /tmp:exec,uid=99,gid=100,size=64m tgtdock:events-check sh -c 'cd /tgt/usr && cc -D_FILE_OFFSET_BITS=64 -D_GNU_SOURCE -O2 -ffunction-sections -fdata-sections -Wl,--gc-sections -I. -x c - -o /tmp/check && timeout 5 /tmp/check' < docker/events-test.c
docker run --rm --network=none --cap-drop=ALL --tmpfs /config:uid=99,gid=100 --tmpfs /disks:uid=99,gid=100,size=96m --entrypoint python3 tgtdock:api-test /events-test.py
```

## Local API test

```sh
docker build --target api-test -t tgtdock:api-test .
docker run --rm --network=none --cap-drop=ALL --tmpfs /config:uid=99,gid=100 --tmpfs /disks:uid=99,gid=100,size=96m tgtdock:api-test
```

This test uses disposable tmpfs storage only. It covers HTTPS setup, session and origin checks, overcommit refusal, offline growth, deletion guards, missing images, symlinks, a changed storage marker and configuration restore. A QEMU iSCSI client holds a session during an unpublish attempt, writes two patterns, checks data after restart, discards one range and verifies zero reads, lower allocation and the retained pattern. A separate client checks CHAP success and rejection. The Linux Docker test passed. It does not test the Unraid FUSE layer, Windows, or power-loss recovery.

**Shutdown with a connected client (isolated API test).** Keep QEMU logged in, send SIGTERM to the disposable manager only, and hold the session beyond 30 seconds. Require one wait message for the connected target, one stop-timeout warning and no `still has it nexus` errors. Verify the target still serves the flushed pattern before normal logout, then require exit 0, control socket cleanup and a successful restore. This does not simulate a Docker timeout or a forced stop.

**Silent client regression (isolated API test).** On a restored target, stop only the disposable QEMU initiator with `SIGSTOP`. The kernel can still acknowledge TCP while the process cannot answer NOP-In. After a 12-second pause, resume the client and leave it idle beyond the original timeout. Require the same socket and a successful pattern read. In a separate session, keep the process stopped. A second authenticated login must fail while the first session is present. Expect the target to return to waiting in 35–50 seconds from a fresh login, before killing the test process. Repeat the same login and verify the previously flushed pattern. This is not a network outage or Windows retry simulation.

**2026-12-15T02:44:49Z — local probe checks passed.** With Docker Desktop Linux 29.8.2, UID 99, no external network, all capabilities dropped and the 96 MiB test mount, the short pause preserved the socket. TGT reported three unanswered probes and the silent session cleared in 39.7 seconds. The second initiator was rejected before expiry and admitted afterwards. Previously flushed data matched.

**2026-12-15T02:47:40Z — active I/O passed in a separate loopback run.** `tgtadm` reported interval 10 and count 3 on a newly published target. QEMU completed 45 write, flush and pattern-read cycles over 45.7 seconds on the same TCP socket. A fresh login read the final pattern. This does not cover a stalled storage backend or a Windows reboot.

**2026-12-14T05:54:50Z — local daemon failure passed.** On Docker Desktop Linux, the test flushed a new 1 MiB pattern, closed the client, then sent SIGKILL only to the test server's `tgtd` child. The API reported `ready=false` and disk state `unknown`, and refused unpublication. Restarting TgtDock with the same tmpfs mounts restored one published target with the same IQN, image inode and capacity. A fresh iSCSI client verified the new pattern, the earlier retained pattern and zeros in the discarded range. This required a service restart, not automatic daemon recovery. The backing OS and tmpfs stayed up; this does not test interruption during a write, Windows reconnect or power loss.

**2026-12-14T06:00:25Z — interrupted create and grow before reconciliation: containment passed, recovery open.** A trigger on the disposable SQLite database delayed the final `offline` update. Once the pending phase was committed and the image reached its new length, the test killed the isolated service process group, removed the trigger and restarted. Both the 1 GiB create and 1 → 2 GiB growth kept the image inode and length observed at interruption. The last 4 KiB of the original 1 GiB disk matched the test marker after both restarts. TGT listed no exports; publish and delete requests returned 409.

The API retained `creating` or `growing` and reported `unavailable`. Creation lacked a committed inode; growth still recorded the old size. The UI gives generic storage advice for this state. Neither operation returned to a usable offline disk. Do not treat this as completed recovery or replace the images. A safe reconciliation procedure and other interruption points remain unverified.

**2026-12-14T06:20:09Z — capacity pressure passed on 96 MiB tmpfs.** A temporary file consumed the remaining space. The dashboard API reported zero free bytes and refused another disk even with overcommit acknowledged. TGT logged `No space left on device` and the iSCSI client reported a failed 4 KiB write to a sparse range. That range still read as zeros and the earlier 1 MiB pattern matched. After releasing the temporary file, a new client wrote and flushed the same range; a separate read verified both patterns. This tests a fully rejected write, not a partial write or a browser warning. Without the exact 96 MiB limit the test skips the fill step.

**2026-12-14T06:31:31Z and 2026-12-14T06:31:50Z — abrupt client exit passed; in-flight write outcome unresolved.** Both the 96 MiB and default tmpfs runs killed a connected QEMU client without iSCSI logout. The dashboard returned to `published` within the five-second check window. A new login read the retained pattern and wrote, flushed and verified a new marker. This exercises a closed TCP connection, not a silent network outage or Windows automatic reconnect.

For a separate 32 MiB write into a sparse range, the test killed the isolated TgtDock process group after allocation started. Allocation increased by 1,740,800 and 2,007,040 bytes respectively. Allocation is not proof that those bytes were committed. In both runs the writer was still pending after five seconds; the test terminated it before restart. Client timeout, retry behavior and the contents of the interrupted range remain unknown. After restart the original target, image inode and size matched. Previously flushed patterns and a zero block just beyond the interrupted range read correctly, and a new write survived a flush and fresh login. This is not a power-loss or write-atomicity guarantee.

The final `tgtdock:local` image also passed an isolated check with two tmpfs locations: HTTPS served the UI and assets, and a disk assigned to `ssd` appeared under `/disks/ssd/.tgtdock` only. Desktop and 390 px browser checks used a sample dashboard response, not a Windows session.

## Local mount recovery test

From the repository root, use Python 3 and the local `desktop-linux` Docker context. The test creates four temporary Docker volumes and removes only those volumes on exit. No host storage is bound. The service and iSCSI client run on loopback as UID 99 with no added capabilities.

```sh
docker --context desktop-linux build --target api-test -t tgtdock:api-test-mounts .
python docker/mount-test.py
```

**2026-12-14T06:29:55Z — secondary mount recovery passed.** The nine-case matrix includes four successful starts with the same configuration and default volumes. The first wrote distinct 4 KiB patterns over iSCSI to two 1 GiB disks. With `/disks/extra` omitted, then mapped to a blank volume, the affected disk was `unavailable`. TGT listed only the default target. Create, publish and delete requests for the missing storage returned 409. No fallback image appeared in the parent directory or blank volume. The default disk accepted writes in both cases. Reattaching the original volume restored both IQNs and all patterns without recreating either disk. The four volumes and test containers were removed.

**2026-12-14T06:29:55Z — five startup refusals protected images before read-only isolation.** With the original images attached, separate disposable `/config` mounts simulated an absent database and a malformed non-SQLite file. The service refused both even with a setup code, neither creating a missing DB nor replacing the malformed one. The real test DB stayed separate. Omitting `/disks` also stopped startup without creating a fallback directory. Making either mapping read-only stopped startup. Visible image paths, inodes, lengths and modification times were unchanged in all five cases. Reattaching the original writable mappings and intact DB verified the recorded patterns and target identities. This tests refusal and recovery with intact originals, not repair of a corrupt DB.

**Original availability issue (before isolation):** even a read-only secondary mount prevented the entire service from starting. The [updated regression checks](#recovery-regression-checks) now require the dashboard and unrelated writable targets to stay available. See the later [kernel mount change](#live-mount-change-and-cold-restore) and [Unraid mapping checks](#windows-reclaim-on-four-unraid-mappings). Physical loss and Mover interaction remain untested.

## 1. Prove the data path

| Check | Procedure | Pass condition |
| --- | --- | --- |
| Runtime isolation | Inspect the effective container settings. Start `tgtd` and query it with `tgtadm` under the proposed non-root identity. Inspect startup diagnostics, socket access, and file limits. | Privileged mode is off. No host devices, Docker socket, host kernel changes, or extra capabilities are needed for the proposed baseline. Record any non-root limitation separately. |
| Windows discovery | Export a disposable file to one authorized PC. Add the configured portal in Windows iSCSI Initiator. Inspect the returned portal and the active session with `Get-IscsiSession`. | The advertised address is reachable from the PC and matches the intended interface and port. The disk appears exactly once. |
| Data integrity | Confirm the new disk by its identity and size before formatting it as NTFS. Write a test file with a known hash. Flush and cleanly disconnect, restart TGT, and reconnect. | IQN, LUN, disk identity, capacity, and file hash are unchanged. Windows does not request reinitialization. |
| Reconnection | Check that both WebUI languages explain the optional Favorite Targets checkbox between Connect and Advanced. Use it to configure a persistent Windows connection. Reboot the test PC, then separately exercise a clean container restart with the same mounts. | The connection recovers without manual target recreation or duplicate disks. Distinguish an automatic reconnect from a manual login. |

Stop if the required data path depends on privileged mode or risks existing data. Investigate the specific failure rather than granting broad host permissions. A bridge-mode trial is optional; published TCP ports alone do not demonstrate discovery.

## 2. Measure thin provisioning

Run separately for each storage type proposed for support: direct pool path, dedicated pool-only share, general user share, and direct array disk. Record the actual path type, not just the name shown in the UI.

1. Create a disposable 8 GiB sparse RAW disk. Confirm the logical size and measure allocated bytes on the host. On Linux, `stat` reports logical size as `%s` and allocated bytes as `%b` multiplied by `%B`. Initial allocation must be substantially smaller than 8 GiB.
2. Test hole punching on a separate disposable file in the same location. Check that its logical size stays fixed, the affected range reads as zeros, and allocated space decreases. Never punch holes directly in a published image.
3. Enable the TGT disk LUN's thin provisioning option only on a compatible path. Format the disposable disk in Windows and measure a new baseline. Write at least 1 GiB of non-compressible data, flush, and confirm that allocation grows. Keep a separate file with a known hash.
4. Delete only the test payload and empty its Recycle Bin if applicable. Let I/O settle and measure allocation **before** requesting ReTrim so that automatic reclaim is counted separately. Run `Optimize-Volume -InputObject $verifiedVolume -ReTrim` on the verified test volume or use `-DriveLetter <test-letter>` instead of `-InputObject` if it has a letter. Let I/O settle and measure again.
5. Confirm unchanged virtual size, a smaller allocated size than after the write, and the original hash for the retained file. Do not expect byte-for-byte recovery of NTFS metadata or snapshot space.

Record sparse creation, host hole punching, and Windows end-to-end reclaim as three independent results. A successful ReTrim command alone is not evidence of space recovery. If allocation cannot be measured reliably, mark reclaim unverified.

## 3. Verify setup and recovery

| Scenario | Expected result |
| --- | --- |
| Fresh Unraid template with one storage path | A user can open the dashboard, secure the administrator account, create a disk, and connect from Windows without editing configuration files or using a shell. |
| Additional bind mount | A disk created on the extra location lands on the intended host path. An ordinary child directory is not listed as a mount. Shared capacity is not double-counted. |
| Missing, read-only, or substituted mapping | Affected exports stay offline with an actionable error. No image appears in the parent mount or container layer. Unrelated verified disks remain intact. |
| Missing configuration or interrupted operation | Existing images are not overwritten or adopted automatically. Restart during create, publish, expansion, or deletion leaves a recoverable state and no duplicate exports. |
| Active client or unavailable session query | Block destructive removal, forced disconnection and published RAW growth. Only verified split layouts may [grow while connected](#online-split-expansion). An unknown session state must not be treated as idle. Unpublishing an idle disk preserves the image. |
| Offline growth and deletion | After growth and reconnect, Windows sees the larger disk and existing hashes match. Shrink requests fail. Cancellation preserves data; confirmed deletion removes only the intended offline test image. |
| Capacity pressure | Use a small, isolated, capacity-limited test filesystem. Verify low-space warnings, visible write errors, and safe recovery. Do not report successful writes that failed. |
| Port conflict or daemon failure | Report the affected service and keep its state accurate. No fallback listener opens on an unintended address. |

## 4. Verify access boundaries

- Confirm unauthenticated users cannot manage disks. Check first-run enrollment, encrypted management access, session expiration, and cross-origin write rejection. Sign in and reload with unrelated cookies set by Unraid on the same host. Test combined HTTP/1.1 and split HTTP/2 Cookie fields with the session both first and last.
- Verify an authorized client can log in. Refuse a disallowed initiator, a wrong CHAP secret, and a second independent writer. Verify the access policy after restart.
- Check logs, process arguments, persisted configuration permissions, and API responses for exposed secrets. Do not retain raw credential-bearing output as evidence.
- Test invalid names, path traversal, symlink escapes, duplicate storage identities, and simultaneous conflicting operations. Only managed test images may change.

## Windows desktop preview checks

Render the production GPUI views with synthetic endpoints, disks and Windows devices in both languages at 790 × 650 and 650 × 490. Cover discovery, first use and rejected login, empty inventory, unknown PC, foreign PC, unavailable storage, a 48-character wide name, multiple storage locations, creation and connection failures, CHAP, connected versus verified devices, persistent disconnect, expansion input, edit, confirmation and completion. Check that fields scroll separately from actions, that a failed connection after creation reports the affected disk and that no further mutation is offered before refresh. Exercise the rendered controls with keyboard and high DPI separately on a disposable Windows system.

Development checks must use synthetic inputs, loopback test services and temporary files only. Run Linux server tests and Clippy plus Windows client tests and the locked portable build. Exercise independent web/desktop expiration and logout, denied desktop operations, bad certificate, malformed data, conflicting ports, open volumes, unknown states and partial success. Never use an existing iSCSI service or disk as a test fixture.

Only with separate approval: in a disposable Windows VM without host disks or shared folders and with a dedicated test server, verify both languages, enrollment refusal, pin mismatch, missing CHAP, RAW creation and publication, scoped login and opt-in reboot login. Verify IQN, portal, LUN and serial, busy refusal, nonforced release on both sides, and continued I/O after app exit. Check a sibling target is untouched. Do not claim live support from unit tests.

### Windows distribution and growth

- With a synthetic successful create response, fail the very first connection check. The UI must retain the disk name and creation result and require refresh. Confirm the experimental label on details, input and confirmation for both waiting and connected split disks. Only connected disks should mention preserving a session.

- Test `change/grow` with increasing total GiB, overcommit denied, published RAW denied, published/connected split eligible, and uncertain or stale selections rejected. On a disposable VM separately verify a connected split session before and after growth; verify the partition is unchanged. Do not use the current host as a live test client.
- Build both Windows packages, compare the embedded EXE and notices with their loose counterparts, and verify the manifest. Test the bundle step with no bundle, partial inputs, an edited artifact and a complete set. Check download links before login in both locales and verify the four responses against the build outputs. In an isolated Docker runtime check the same files under `/app/web/downloads/windows` as the runtime UID. On a disposable VM verify install, shortcut, upgrade and removal without storage or session changes.
- Local preview evidence: the synthetic HTTPS transaction, growth eligibility and mock session tests passed. The unexecuted NSIS payload matched the portable EXE and notices. The bundle script accepted the complete and absent sets and rejected partial or modified files. A loopback dashboard fixture served the production web build and four matching downloads in the Korean/English UI check. This is not evidence of Docker execution, live storage, a signed release or successful installation.

## Windows references

- [Microsoft: Thin provisioning and SCSI UNMAP](https://learn.microsoft.com/en-us/windows-hardware/drivers/storage/thin-provisioning)
- [Get-IscsiSession](https://learn.microsoft.com/en-us/powershell/module/iscsi/get-iscsisession) and [Optimize-Volume](https://learn.microsoft.com/en-us/powershell/module/storage/optimize-volume)
