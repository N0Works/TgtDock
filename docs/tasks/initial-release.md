# TgtDock first-release TASK checklist

## Document maintenance rules

- Use this checklist to track progress and resume work, not as a work diary or execution log.
- Keep only work items, acceptance criteria, the current position, the next action, and brief blockers.
- Replace stale status instead of appending a history of changes.
- Do not include logs, test result lists, review conversations, approval history, failed attempts, or detailed designs. Link to separate documents when needed.
- Keep current permissions and restrictions brief. Do not carry prior approval into a new scope.
- Do not add record-keeping sections, work scope, or acceptance criteria without confirming scope changes with the user.

## Progress rules

- Check each subtask immediately after implementation and verification. Mark a TASK complete only when all its subtasks and acceptance criteria are satisfied.
- Keep automated tests from earlier tasks passing. Do not mark partially verified work complete.
- If implementation conflicts with the [specification](../spec.md), review the spec and raise the decision before expanding scope.

## Current position

**Preview only.** See [release readiness and supporting evidence](../validation.md#release-readiness-after-the-eleven-trials). TASKs 1 and 2 are complete, including [isolated mount replacement and backup recovery](../validation.md#live-mount-change-and-cold-restore). TASK 3 covers the [post-deployment Windows workflow](../validation.md#candidate-gui-trial) and [preview claims](../validation.md#support-claim-review). These checks do not certify every Docker host or authorize a stable release.

**Next:** The [local regression](../validation.md#local-candidate-pair) covers the updated examples and dashboard. The [two-VM integrity trial](../validation.md#two-vm-debian-integrity-trial) used the preceding pair. Follow the [release handoff](release-handoff.md) for [CI and release checks](../validation.md#docker-hub-release-checks) on the reviewed revision.

On a disposable Windows client, [check first-run guidance](../validation.md#inline-setup-checks) with the iSCSI service stopped. For the disk type selector, [verify the Windows display](../validation.md#reported-disk-type) on a disposable target before claiming that Windows refreshes the label in place.

Keep fault injection isolated. Do not repurpose the active container, force logout or bypass the single-writer guard. Confirm zero sessions on both ends before maintenance. Review [site precautions](../validation.md#site-specific-precautions) before reuse. Deployment, tags and publication require separate approval.

## TASK 1. Prove TGT feasibility

- [x] **TASK 1 complete**

### Subtasks

- [x] **1.1** Select a TGT build and verify runtime permissions and local management access.
- [x] **1.2** Test Windows discovery, disk I/O, and persistent reconnection.
  - [x] Verify discovery, CHAP login, NTFS I/O, controlled logout and manual reconnect with the original probe.
  - [x] Verify boot login without intervention, disk availability and data integrity after Windows restart. Recovery was delayed.
  - [x] Verify the probe settings on restored Unraid targets and the original NTFS probe after a controlled manual reconnect.
  - [x] Recheck automatic recovery with probes enabled: TCP after 33.5 seconds, NTFS after 33.9 seconds, original probe hash verified.
  - [x] Verify persistent recovery and probe integrity after a separate clean container restart. Registration persisted; recovery after explicit logout was manual.
- [x] **1.3** Measure sparse creation, hole punching, and Windows space reclaim for each proposed storage type.

### Acceptance criteria

- [x] **1.A** The Windows test disk preserves its identity and data across restarts without privileged mode.
- [x] **1.B** Storage support claims distinguish sparse allocation from verified end-to-end reclaim.

## TASK 2. Manage storage and exports

- [x] **TASK 2 complete**

### Subtasks

- [x] **2.1** Implement and test mount enrollment, image creation, capacity reporting, and offline expansion.
- [x] **2.2** Implement and test target access rules, publication, unpublication, and guarded image deletion.
- [x] **2.3** Verify restart reconciliation and recovery from missing storage, interrupted operations, and capacity errors.

### Acceptance criteria

- [x] **2.A** A missing or changed mount cannot silently redirect I/O or cause replacement images to be created.
- [x] **2.B** Unauthorized access and unsafe changes are rejected. Existing data survives normal management operations.

## TASK 3. Deliver the dashboard and client setup

- [x] **TASK 3 complete**

### Subtasks

- [x] **3.1** Verify secure first-run setup and administrator access.
- [x] **3.2** Verify the dashboard, disk actions, capacity warnings, and Windows connection instructions. Verify the [inline setup checks](../validation.md#inline-setup-checks) with a disposable Windows client.
  - [x] Replace Windows screenshots with localized menu paths and CHAP field guidance. Verify the dashboard in both languages on desktop and at 390 px with synthetic data.
  - [x] Check the [live dashboard and connection instructions](../validation.md#unraid-installation-and-live-webui-checks) in both languages with a connected disposable disk and a waiting target. The [disposable Windows trial](../validation.md#candidate-first-use-on-unraid) covered the Korean desktop path, capacity warning, live allocation and safe disconnect. The [updated candidate](../validation.md#candidate-gui-trial) passed both languages, both widths, client switching and all four system clipboard checks.
- [x] **3.3** Test the Docker image with one and multiple storage mappings.
  - [x] Match the installed single-location template to the running container and validate multiple mappings in isolated Docker.
  - [x] Verify multiple storage mappings through an [independent Unraid template](../validation.md#separate-unraid-template-with-two-storage-mappings).
- [x] **3.4** Verify Open-iSCSI on Debian and Ubuntu. Keep Linux in preview for these limited configurations.
  - [x] Verify discovery, CHAP login, ext4 I/O, reclaim, growth, logout and reboot login on [Debian 13 VM loopback](../validation.md#debian-kernel-initiator-test).
  - [x] Repeat on a [disposable Ubuntu VM](../validation.md#ubuntu-kernel-initiator-on-unraid) and check a remote target with a non-default port.
  - [x] Verify [UUID-based boot mounting](../validation.md#ubuntu-boot-login-and-mounting) separately from automatic login, including an unavailable target.

### Acceptance criteria

- [x] **3.A** On a running server, create and publish a new disk in the dashboard and connect from Windows iSCSI Initiator without shell commands or configuration file edits. See the [GUI trial](../validation.md#candidate-gui-trial).
- [x] **3.B** The dashboard reflects live service, session, and storage state. The [validation plan](../validation.md) has evidence for every advertised capability.
