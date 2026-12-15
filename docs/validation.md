# Unraid and Windows validation plan

**Status: partial field validation.** Local Docker checks and the [direct-pool checks](#unraid-and-windows-observations) below do not establish compatibility with other storage mappings. Use a separate Windows PC and disposable storage on an isolated network. Never initialize an existing disk or fill a production pool.

Record the Unraid, Docker, TGT, and Windows versions, container image digest, runtime UID/GID and capabilities, network mode, backing filesystem, mapping type, and Mover policy. For each check record the expected and observed results, a UTC timestamp, and pass, fail, or not tested. Redact secrets and personal identifiers.

## Unraid and Windows observations

One disposable 1 GiB NTFS disk on a direct cache-pool mount, host networking, privileged mode off, Windows iSCSI Initiator with CHAP. Image ID `sha256:d9472c7f8bc5cc5f6d7120098a7387f6b674eb81483aca42a3d709de65c765e0`. The exact host versions, backing filesystem and Mover policy still need confirmation.

- **2026-12-13T15:47:37Z — sparse allocation and reclaim passed for this sample.** The new image allocated zero bytes. After a 512 MiB write and deletion, allocation stayed at 530.39 MiB for at least 10 seconds. Windows ReTrim released 536,870,912 bytes on the server. A retained 8 MiB file still matched its SHA-256. This smaller trial does not replace the full storage matrix in section 2.
- **2026-12-14T05:50:53Z — clean container restart passed with manual login.** Flushed an 8 MiB probe and confirmed no sessions on either side before restarting only TgtDock. The same image inode, target IQN, LUN 1 and access rules returned automatically. After manual login, the disk ID, GPT partition GUID, drive letter, capacity and SHA-256 matched. NTFS reported Healthy. Removed only the probe. Persistent Windows login and Unraid host reboot remain untested.

### Follow-up observations

- After a Windows reboot with nonpersistent login, the portal remained but discovery returned no matching target. Refreshing that portal with `Update-IscsiTargetPortal` returned one match. Check discovery before adding a duplicate portal. A logout request also left a session active; confirm both Windows and TGT report zero sessions before restarting.
- After container restart, two `control.0` socket files remained under separate runtime directories. Only one was live in `/proc/net/unix`. Check the live socket rather than the first filesystem match. Review runtime directory cleanup separately.

## Recovery regression checks

**2026-12-14T06:44:12Z — integrated local checks passed.** This section supersedes the earlier observations for the new build only. No Unraid installation or Windows session was changed.

| Scenario | Result |
| --- | --- |
| Interrupted create and expansion | Both completed files returned offline with the recorded identity and exact size. Only an explicit publish exported them. The previous end-of-disk marker survived. An original-length growth stayed at its old size. Missing or wrong inode and unexpected length stayed in review; publish and delete were refused. |
| Read-only mappings | Both `primary-ro` and `extra-ro` isolated the affected disk while the dashboard and writable target remained available. Writes on the unaffected disk survived restoration. All nine volume cases passed, including the three expected refusals. No test volumes or containers remained. |
| Control socket | Normal shutdown removed the endpoint. Crash restarts reused the private path. An active listener, symlink and ordinary file were all preserved and startup refused. No cleanup of legacy random paths was attempted. |
| Lost client and interrupted I/O | Client exit released the session. The service was killed after 3,358,720 bytes of new allocation during a 32 MiB request. On restart the original QEMU request completed within the observation window and all 32 MiB matched. Retained patterns and new I/O passed. This single outcome does not establish atomicity, Windows retry timing or power-loss safety. |
| Windows support and UI | Mock cmdlets passed on Windows PowerShell and PowerShell Core. A browser with sample data verified read-only and interrupted-operation messages, both helper commands and a 390 px drawer. Real Windows discovery and logout behavior still need field validation. |

Rust formatting, six unit tests, Clippy with warnings denied, the engine and 96 MiB API checks, TypeScript/Vite build and local runtime image build passed. The historical failures below describe the pre-change builds.

- Run `windows/test.ps1` in PowerShell with mocked cmdlets only. It verifies portal scoping, one conditional refresh, delayed logout, lingering sessions and disk handles, ambiguous configuration and query failures. See [Microsoft's portal refresh](https://learn.microsoft.com/en-us/powershell/module/iscsi/update-iscsitargetportal) and [session query](https://learn.microsoft.com/en-us/powershell/module/iscsi/get-iscsisession). Real PC login and logout remain separate field checks.
- The API test now requires a single fixed control socket during operation and no socket after a clean stop. Check both abrupt and normal restarts. Completed matched create/grow operations must recover offline without an export. A growth interrupted before resize retains its original size. Missing or inconsistent evidence must remain in review with publication and deletion blocked.
- Keep the original QEMU writer alive across restart. Observe it for up to 15 seconds without issuing a second write. A success requires a complete pattern match; record error or pending results as unconfirmed. Always check previously flushed data separately.
- The mount matrix now requires both read-only data mount cases to isolate only the affected target. Verify new writes on the other disk after remounting both writable. Missing primary and absent or malformed configuration remain startup refusals.

## Linux client preview checks

- Check both languages before and after login. Only the Linux guide should show separate boot login and mount sections. Verify the copy action preserves the selected IQN, non-default port and default interface. Only `node.startup` may be updated. The mount example must not be a runnable command.
- On a disposable client, check boot login and mounting separately. Verify the filesystem UUID and type against LUN 1, validate the edited fstab with `findmnt --verify`, then reboot. Compare `iscsiadm -m session` and `findmnt --mountpoint <path> -o TARGET,UUID` before writing. Repeat with the target unavailable: boot should continue with `nofail`. Do not write to an unmounted path.

**2026-12-14T07:46:39Z — preview checks passed; kernel initiator not verified.** Debian 13 on WSL 2.4.11.0 ran kernel `5.15.167.4-microsoft-standard-WSL2`. Its running `/proc/config.gz` explicitly disabled `CONFIG_SCSI_ISCSI_ATTRS` and `CONFIG_ISCSI_TCP`; the TCP transport was absent and `open-iscsi` was not installed. Installing userspace tools alone would not provide a block device. No WSL kernel, client settings or Unraid data were changed.

- WSL: Rust formatting, seven unit tests, Clippy and `sh -n` on the generated command snippets passed. Syntax checking did not execute the commands.
- Docker Desktop Linux (Engine 29.8.2): the [API test](#local-api-test) used a disposable 1 GiB LUN on a 96 MiB tmpfs. The TGT target accepted a Debian-style IQN with multiple colons. Discovery showed the target to the matching initiator and hid it from a different IQN at the same address. CHAP rejected the wrong secret. Two separate libiscsi requests read the same LUN 1 capacity, returning to the published state after each. The runtime image built. These checks use the Linux userspace client, **not** `iscsiadm` or kernel filesystem I/O.
- Node 24.19.0 in `web/`: `node --test test/initiator.test.mjs test/guidance.test.mjs test/i18n.test.mjs` (seven tests), `npm run build`, and template XML parsing passed. Browser fixtures covered input rejection, guide switching, creation to publication, isolation of Windows and Linux commands, a non-default port, 390 px layout, Korean and English, and session transitions with unpublish blocked while connected. No command was run on a remote client.

**Follow-up:** the [Debian kernel test](#debian-kernel-initiator-test) below supersedes the earlier userspace-only limitation for that VM. Repeat on Ubuntu and verify the remote-client case before promoting the preview.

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

## Inline setup checks

- In both languages on desktop and at 390 px, verify the Windows initiator path in the new disk form. Check discovery, address/port, inactive target selection, optional reconnection before Advanced, CHAP username replacement and Favorite Targets in the published disk guide. Switch languages and clients. Four Windows copy actions must preserve the exact values; never display a secret or request a Windows screenshot. Only Linux should show sample IQN and `lsblk` images. Check keyboard expansion, full-size links and reading without images. Confirm the packaged guide contains only the two synthetic Linux examples.

**2026-12-14T07:29:36Z — local checks passed.** With Node 24.19.0 in `web/`, `node --test test/guidance.test.mjs test/i18n.test.mjs` passed all five tests and `npm run build` passed. Covered UTF-8 byte boundaries, setup code reuse, confirmation mismatch and storage availability at the 64 MiB cutoff. Parsed the Unraid template and checked that the code stays masked, blank by default and removable. Rust formatting, six unit tests and Clippy passed in Debian WSL. The Docker Desktop Linux [API test](#local-api-test) verified the authenticated presence flag without disclosing the code, its absence on public status, and a false flag after restart without the variable. The local runtime image built successfully.

The built WebUI used a loopback fixture in ego-browser. Checked first-run help, rejection of code reuse and mismatched passwords, omitted confirmation in the request, the removal reminder and sign-in after simulated restart. A browser overlay intercepted the initial password-form click. Keyboard submission exercised validation; successful enrollment and sign-in used native `requestSubmit()` rather than pointer interaction. Checked blocked storage, creation opening the correct offline disk, explicit publication, separate address and non-default port, target and CHAP name, then the automatic switch to connected guidance and disabled unpublication. Reviewed desktop and 390 px Korean layouts and the English connection state. This does not validate Unraid template application, password manager behavior, real Windows login or first-time user completion without help. Keep 3.2 and 3.A open.

## WebUI language checks

**2026-12-14T07:11:42Z — local checks passed.** In `web/` with Node 24.19.0, run `npm ci --no-fund --no-audit`, `node --test test/i18n.test.mjs` (two tests) and `npm run build`. TypeScript checks the Korean catalog against the English keys and message signatures. The tests cover value preservation, counts and API error mapping.

The built dashboard ran in ego-browser with a loopback fixture API. A simulated `ko-KR` browser opened setup in Korean; `fr-FR` opened sign-in in English. Changing the language preserved the typed password and translated the existing error. Both saved choices overrode browser defaults. With browser storage blocked, switching still worked on the current page. Checked the page title and language, capacity warning and accessible name, disk creation panel, exact disk and image names in deletion prompts, PowerShell command text, grouped counts and a rejected image confirmation. Desktop and 390 px dashboard screenshots showed the Korean labels without horizontal overflow. No production server, real login or disk operation was involved. This does not establish live dashboard acceptance (3.2).

## Image review checks

**2026-12-14T06:59:41Z — local checks passed.** The [API test](#local-api-test) used a 96 MiB tmpfs and disposable 1 GiB sparse images. Differently allocated but byte-identical images grouped together. A last-byte difference did not match. Registered images were protected and published images excluded. Tests rejected unauthenticated requests, a foreign origin, a path in place of a scan ID, stale selections, changed storage identity, a held file lock, same-size rewrites, symlink and hard link candidates, and a failed TGT query.

A quarantine survived restart. Restore refused a name collision and later succeeded without overwriting data. Direct purge, a wrong name and substitution of a different file at the quarantine path were rejected. Confirmed purge removed only the selected image. The nine-case mount matrix checked skipped locations and live targets. The desktop browser used fixture data to exercise comparison, quarantine, restore and rejected/confirmed deletion. A 390 px check covered the inventory panel. Rust tests, Clippy, web and runtime builds passed. No production images were scanned. Large-array throughput, Unraid filesystem support for no-replace rename and physical space recovery after purge remain unverified.

## Split image checks

Use `docker/split-test.py` in the isolated exported `api-test` root described below, with fresh Btrfs filesystems at `/disks` and `/disks/extra` (512 and 768 MiB), a 192 MiB `/config` tmpfs and only loopback. Never use real storage. Check invalid layouts, a 500 GiB virtual disk with 125 sparse parts, placement, SCSI capacity, boundary reads and writes, physical bytes, flush, discard, incremental tracking, per-mount sharing, growth across short parts, restart, missing and replaced files, cleanup protection and deletion. Run the existing RAW suites separately.

**2026-12-14T12:48:38Z — isolated local checks passed.** Docker Desktop 29.8.2, exported `api-test` root `sha256:c0aa9df6c0d72…`, Debian WSL2 5.15.167.4, btrfs-progs 6.14, UID 99, private mount, PID and network namespaces. The [split test](../docker/split-test.py) used the two loop images above. `iscsi-readcapacity16` reported one 500 GiB LUN. All 125 parts initially had zero allocated blocks; placement was 196 and 304 GiB of logical capacity. QEMU read back a 128 KiB boundary write, also verified directly on both filesystems. A 1 KiB boundary update triggered 128 KiB of incremental inspection. Six identical blocks yielded four local matches. One additional RAW disk matched a local part; independent writes and RAW deletion preserved the split disk.

- Restart restored the export. Growth to 501 then 506 GiB preserved all original inodes and data across the short-part boundary. Renaming a part to `.raw` while published blocked a new login, prevented startup restoration and did not offer the file for cleanup. A same-size substitute failed publication. Restoring the original allowed readback and confirmed deletion. The existing RAW API, engine, Btrfs ioctl, login-priority and idle suites also passed.
- A local browser fixture verified the RAW default, all four part sizes, combined capacity, the two-location create payload, and Korean split summaries without horizontal overflow at 390 px. It did not connect to Unraid.

Still required in the field: Unraid path behavior, Windows clients, pressure on one member, descriptor and memory limits, prolonged random I/O, interrupted multi-file operations and power-loss recovery. A passing loopback test is not evidence of redundancy or atomic multi-file writes.

### Online split expansion

Run the [split test](../docker/split-test.py) in the same isolated environment. The test uses the Debian bookworm `api-test` image's libiscsi7 (1.19.0, amd64) for a persistent session with automatic reconnection disabled. Check waiting growth, continuous writes to existing space, capacity-change notification, READ CAPACITY(16), writes across the old end and in the last new block, and readback after restart. Reject shrink, missing parts, unconfirmed overcommit and published RAW growth. Inject a failure saving the final layout after preparation; verify that the old size survives a restart without adopting or deleting unused files.

**2026-12-14T13:36:55Z — isolated local checks passed.** Docker Desktop 29.8.2, `api-test` root `sha256:d838ce03a8031…`, Debian WSL2 5.15.167.4 and btrfs-progs 6.14, with the same two disposable mounts and UID 99 as above. The published LUN grew from 500 to 501 GiB while waiting. During 501 → 506 GiB growth the client completed 17 write/read cycles in existing space. It handled one 06/2A/09 response by retrying the rejected command and confirmed capacity and new data on the same session. Both new and old data survived restart. This tests an initiator that handles Unit Attention, not automatic rescan on every OS.

- A SQLite trigger rejected the final 507 GiB save. The LUN remained at 506 GiB and restarted there. A separate fixture then simulated a committed 507 GiB layout with TGT still at 506 GiB. The dashboard required review, a second growth was refused, and restart restored 507 GiB with the prior data intact. Offline expansion to 508 GiB also passed. The separate RAW Btrfs and ioctl checks passed, including authenticated maintenance interruption, change tracking and idle scheduling.
- A local browser fixture submitted total sizes from the waiting and connected split views in English and Korean, checked the Windows and Linux rescan hints and found no horizontal overflow at 390 px. The published RAW view had no expansion button.

Repeat on disposable Windows and Linux clients before claiming host support. Verify rescan, application I/O under load, expansion of an eligible partition and filesystem, loss of the activation acknowledgement, power loss, low space and descriptor exhaustion. Do not test against real disks.

## Btrfs maintenance checks

**Experimental, not verified on Unraid.** Never use production images. Rust unit tests cover analysis, session eligibility, cancellation and UTC scheduling. To test the real ioctl on a disposable direct Btrfs directory, run `TGTD_TEST_BTRFS=/path/to/disposable-directory cargo test --locked btrfs_sharing_preserves_independent_writes -- --ignored`. The test uses temporary files only, checks both kinds of matches, rejects differing bytes and verifies independent writes.

**2026-12-14T09:43:47Z — isolated local checks passed.** Debian WSL2 (5.15.167.4, btrfs-progs 6.14), a disposable 512 MiB Btrfs loop image and the exported Docker `api-test` filesystem (`sha256:17b7711f81f05…`) ran [the integration test](../docker/btrfs-test.py) as UID 99 in private mount, PID and loopback-only network namespaces. For reproduction, place the script at `/btrfs-test.py` in an isolated `api-test` root, use separate fresh writable tmpfs `/config` and disposable Btrfs `/disks`, and run `python3 /btrfs-test.py` instead of the standard entrypoint. The application itself does not mount storage or require elevated permissions.

- QEMU kept one CHAP session open; that disk was skipped and the client read back its pattern. Both manual operations selected the waiting and offline disks, matched 448 KiB of 512 KiB scanned and returned the original targets. A subsequent 64 KiB write did not affect the other ranges or disk. The separate Btrfs ioctl test passed, including rejection of differing data. These are logical matches, not measured savings.
- Rust tests, Clippy, formatting, the Docker tmpfs API suite, Node 24 web build and nine web tests passed. Browser fixtures exercised schedule saving, analysis, cancellation, busy controls, connected status and a 390 px frame. Real Unraid mappings, interrupted maintenance and unattended overnight operation remain unverified.

**2026-12-14T10:08:48Z — local schedule checks passed.** Rust tests covered legacy SQLite migration, Seoul date rollover, New York daylight-saving gaps and repeats, invalid input and disabling. Docker API checks covered omitted zones, explicit Asia/Seoul, zone validation and retaining the disabled preference across restart. Browser fixtures confirmed the Seoul 04:00 default, 24 hour options and 60 minute options, a zone-only change, 23:59 America/New_York, a 390 px frame, Korean and English, and unchanged legacy 19:00 UTC. No overnight field trial.

**2026-12-14T10:47:21Z — incremental scan checks passed.** The exported `api-test` root (`sha256:1c91256b2785…`) used private mount, PID and network namespaces, a fresh 512 MiB Btrfs loop image and a 192 MiB configuration tmpfs. Three QEMU iSCSI disks had 768 KiB of eligible data. A clean repeat examined zero image data blocks. After a rewrite, UNMAP, new data, a service restart and a separate full analysis, optimization reused all three disk records, scanned 128 KiB and matched 64 KiB. A 1 KiB write straddling a block boundary triggered two blocks. A truncated change map caused a full scan while preserving the manually offline disk and client data. These are small-sample correctness checks, not throughput or space savings measurements. The Btrfs ioctl test, Docker engine/API tests, Rust tests and Clippy, WebUI tests and build passed. Browser fixtures verified the incremental count, zero-data result and cache warning in Korean or English.

**2026-12-14T11:53:28Z — local login priority checks passed.** Docker Desktop 29.8.2, exported `api-test` root (`sha256:94786047370b…`), Debian WSL2 5.15.167.4, btrfs-progs 6.14, private mount/PID/network namespaces, UID 99, a new 512 MiB Btrfs loop image and a 192 MiB configuration tmpfs. The test briefly stopped only the TgtDock process during analysis and again during optimization, leaving TGT live. Discovery still listed the target. Rejected CHAP and IQN attempts left the job untouched. A valid QEMU iSCSI login signaled the whole job while the scanner held the lock. The client could not finish its write until the scanner resumed and yielded. Both jobs reported `preempted`; readback, the next optimization and a subsequent 64 KiB incremental check passed. The separate Btrfs ioctl test, 14 Rust tests, Clippy, formatting, both Docker smoke tests, nine WebUI tests and the Node 24 build passed. This does not measure handoff latency on a loaded server.

**2026-12-14T12:17:33Z — local idle and per-disk checks passed.** Docker Desktop 29.8.2, exported `api-test` root (`sha256:3f4b09e425bb…`), Debian WSL2 5.15.167.4, btrfs-progs 6.14, private mount/PID/network namespaces, UID 99, a fresh 512 MiB Btrfs loop image and 192 MiB configuration tmpfs. With one-minute idle mode saved across restart, a QEMU client changed 64 KiB and disconnected. The automatic run reused three records and scanned 64 KiB. After a read-only connection, a separate analysis report remained untouched for 82 seconds. When a previously excluded disk joined, two records were reused and only five of twelve blocks scanned. A corrupt change map rebuilt one disk, not its two peers. Disks optimized apart rejoined with three records reused, zero newly scanned bytes and matches confirmed by candidate reads. Both login-priority tests passed. Rust (15 tests plus the isolated ioctl), Clippy, formatting, Docker engine/API, nine web tests and the Node 24 build passed. A browser fixture exercised saving the 10-minute default, English and Korean summaries, 24/60 clock options and a 390 px Korean viewport. No Unraid standby or large-scale performance measurements.

For incremental checks, use at least 128 MiB of free space on the disposable `/config` mount. Run `docker/btrfs-test.py` with the matching patched TGT build. Verify clean reruns, existing candidates, new and discarded data, repeat exports, restart, full analysis without consuming changes, writes crossing a 64 KiB boundary and full fallback on a broken map. Compare `scanned` with changed data, not with the virtual size. Rust tests also check index corruption, changed membership, cancellation and invalidation of obsolete candidates. Expect only the affected disk to rebuild after corrupting its bitmap. Compare disks optimized apart on reunion: all valid records should be reused and cross-run matches byte-verified even if no new blocks were scanned.

For idle checks allow at least three minutes. With a one-minute setting, restart, change one 64 KiB block over iSCSI, disconnect and verify the delayed automatic run. Reconnect read-only and check that the latest analysis report is not replaced. Also test a complete session between observations, a connected but inactive PC, a manual stop, mixed idle ages and invalid combinations of daily and idle settings. On a disposable Unraid host separately observe drive standby with the dashboard closed and no other clients. Do not infer spin-down from zero scanned bytes.

Remaining field checks:

- On an isolated server with disposable disks, capture sizes, inodes and checksums before and after analysis and optimization. Include same-file repeats, multiple disks, different data, sparse areas and another mapping. Check actual shared extents separately from matching bytes. Repeat after modifying just one client copy.
- Include an offline disk, a waiting target and a connected PC. Verify connected I/O continues and waiting targets remain discoverable. Check bad IQN and CHAP attempts do not stop work. Race an authenticated login against preparation, scanning and cache replacement. Expect the entire job to yield, existing shares to remain intact, and first I/O to wait for safe release. Check data and subsequent incremental scans. Cancel midway, fail a query or ioctl and restart mid-job. Check that disk management is blocked during work. Never force a session off.
- Check a 04:00 Asia/Seoul schedule at 19:00 UTC the previous day, including browser closure, service restart, changing the management PC’s time zone and disabling. Confirm a migrated UTC row keeps its time and previous claim. Reject invalid zones and times, skip nonexistent local minutes and claim a repeated minute just once. Check 00:00 and 23:59, both languages, concurrent requests and narrow screens. Verify non-Btrfs mappings, unavailable mounts, stale identities, links and orphan files cannot be optimized.

## Runtime source and notices

Build the final runtime locally. From a stopped disposable container, copy `/usr/share/doc/tgtdock/` to a fresh temporary directory. Verify the TGT archive hash and compare the Dockerfile, patch, headers and license files to the source checkout. Follow the [offline rebuild steps](../THIRD_PARTY_NOTICES.md) and confirm that all seven patched upstream files retain dated notices. Compare the bundled dashboard licenses against the installed packages after `npm ci`. Review the [distribution terms](../THIRD_PARTY_NOTICES.md) and changes to the packaged dependencies before authorizing a version tag.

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

## Local API test

```sh
docker build --target api-test -t tgtdock:api-test .
docker run --rm --network=none --cap-drop=ALL --tmpfs /config:uid=99,gid=100 --tmpfs /disks:uid=99,gid=100,size=96m tgtdock:api-test
```

This test uses disposable tmpfs storage only. It covers HTTPS setup, session and origin checks, overcommit refusal, offline growth, deletion guards, missing images, symlinks, a changed storage marker and configuration restore. A QEMU iSCSI client holds a session during an unpublish attempt, writes two patterns, checks data after restart, discards one range and verifies zero reads, lower allocation and the retained pattern. A separate client checks CHAP success and rejection. The Linux Docker test passed. It does not test the Unraid FUSE layer, Windows, or power-loss recovery.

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

**Original availability issue (before isolation):** even a read-only secondary mount prevented the entire service from starting. The [updated regression checks](#recovery-regression-checks) now require the dashboard and unrelated writable targets to stay available. Live mount loss and Unraid share behavior remain untested.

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
4. Delete only the test payload, empty its Recycle Bin if applicable, and request ReTrim on the verified test volume using `Optimize-Volume -DriveLetter <test-letter> -ReTrim -Verbose`. Wait for I/O to settle and measure allocation again.
5. Confirm unchanged virtual size, a smaller allocated size than after the write, and the original hash for the retained file. Do not expect byte-for-byte recovery of NTFS metadata or snapshot space.

Record sparse creation, host hole punching, and Windows end-to-end reclaim as three independent results. A successful ReTrim command alone is not evidence of space recovery. If allocation cannot be measured reliably, mark reclaim unverified.

## 3. Verify setup and recovery

| Scenario | Expected result |
| --- | --- |
| Fresh Unraid template with one storage path | A user can open the dashboard, secure the administrator account, create a disk, and connect from Windows without editing configuration files or using a shell. |
| Additional bind mount | A disk created on the extra location lands on the intended host path. An ordinary child directory is not listed as a mount. Shared capacity is not double-counted. |
| Missing, read-only, or substituted mapping | Affected exports stay offline with an actionable error. No image appears in the parent mount or container layer. Unrelated verified disks remain intact. |
| Missing configuration or interrupted operation | Existing images are not overwritten or adopted automatically. Restart during create, publish, expansion, or deletion leaves a recoverable state and no duplicate exports. |
| Active client or unavailable session query | Expansion, destructive removal, and forced disconnection are refused. Unpublishing an idle disk preserves the image. |
| Offline growth and deletion | After growth and reconnect, Windows sees the larger disk and existing hashes match. Shrink requests fail. Cancellation preserves data; confirmed deletion removes only the intended offline test image. |
| Capacity pressure | Use a small, isolated, capacity-limited test filesystem. Verify low-space warnings, visible write errors, and safe recovery. Do not report successful writes that failed. |
| Port conflict or daemon failure | Report the affected service and keep its state accurate. No fallback listener opens on an unintended address. |

## 4. Verify access boundaries

- Confirm unauthenticated users cannot manage disks. Check first-run enrollment, encrypted management access, session expiration, and cross-origin write rejection. Sign in and reload with unrelated cookies set by Unraid on the same host. Test combined HTTP/1.1 and split HTTP/2 Cookie fields with the session both first and last.
- Verify an authorized client can log in. Refuse a disallowed initiator, a wrong CHAP secret, and a second independent writer. Verify the access policy after restart.
- Check logs, process arguments, persisted configuration permissions, and API responses for exposed secrets. Do not retain raw credential-bearing output as evidence.
- Test invalid names, path traversal, symlink escapes, duplicate storage identities, and simultaneous conflicting operations. Only managed test images may change.

## Windows references

- [Microsoft: Thin provisioning and SCSI UNMAP](https://learn.microsoft.com/en-us/windows-hardware/drivers/storage/thin-provisioning)
- [Get-IscsiSession](https://learn.microsoft.com/en-us/powershell/module/iscsi/get-iscsisession) and [Optimize-Volume](https://learn.microsoft.com/en-us/powershell/module/storage/optimize-volume)
