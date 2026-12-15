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

See [Linux client preview checks](../validation.md#linux-client-preview-checks), [WebUI language checks](../validation.md#webui-language-checks), [image review checks](../validation.md#image-review-checks), [local recovery checks](../validation.md#recovery-regression-checks) and [field observations](../validation.md#unraid-and-windows-observations). Next: verify the Windows helper and persistent login on a disposable client (1.2). Interrupted publication/removal, silent link loss, live mount changes and the remaining storage matrix are open. [Split image checks](../validation.md#split-image-checks) passed on two disposable WSL2 mounts; repeat on disposable Unraid direct mounts before relying on multiple disks. Verify [online split expansion](../validation.md#online-split-expansion) and guest volume growth on disposable Windows and Linux clients. Defer Unraid host reboot. Follow the [Docker Hub release checks](../validation.md#docker-hub-release-checks) before the first image release. Do not tag, publish images or deploy to Unraid without separate approval. Separately, repeat [Btrfs maintenance checks](../validation.md#btrfs-maintenance-checks) on a disposable Unraid direct mount, including authenticated login during analysis and optimization, per-disk cache reuse, idle scheduling and HDD standby, cache space pressure, unattended daily runs and recovery, before any support claim.

## TASK 1. Prove TGT feasibility

- [ ] **TASK 1 complete**

### Subtasks

- [x] **1.1** Select a TGT build and verify runtime permissions and local management access.
- [ ] **1.2** Test Windows discovery, disk I/O, and persistent reconnection.
- [ ] **1.3** Measure sparse creation, hole punching, and Windows space reclaim for each proposed storage type.

### Acceptance criteria

- [ ] **1.A** The Windows test disk preserves its identity and data across restarts without privileged mode.
- [ ] **1.B** Storage support claims distinguish sparse allocation from verified end-to-end reclaim.

## TASK 2. Manage storage and exports

- [ ] **TASK 2 complete**

### Subtasks

- [x] **2.1** Implement and test mount enrollment, image creation, capacity reporting, and offline expansion.
- [x] **2.2** Implement and test target access rules, publication, unpublication, and guarded image deletion.
- [ ] **2.3** Verify restart reconciliation and recovery from missing storage, interrupted operations, and capacity errors.

### Acceptance criteria

- [ ] **2.A** A missing or changed mount cannot silently redirect I/O or cause replacement images to be created.
- [x] **2.B** Unauthorized access and unsafe changes are rejected. Existing data survives normal management operations.

## TASK 3. Deliver the Unraid setup and dashboard

- [ ] **TASK 3 complete**

### Subtasks

- [x] **3.1** Verify secure first-run setup and administrator access.
- [ ] **3.2** Verify the dashboard, disk actions, capacity warnings, and Windows connection instructions. Repeat the [inline setup checks](../validation.md#inline-setup-checks) on Unraid with a disposable Windows client.
  - [x] Replace Windows screenshots with localized menu paths and CHAP field guidance. Verify the dashboard in both languages on desktop and at 390 px with synthetic data. Live Windows validation remains part of 3.2.
- [ ] **3.3** Test the Docker image and Unraid template with one and multiple storage mappings.
- [ ] **3.4** Verify Open-iSCSI on Debian and Ubuntu. Keep preview status until verified.
  - [x] Verify discovery, CHAP login, ext4 I/O, reclaim, growth, logout and reboot login on [Debian 13 VM loopback](../validation.md#debian-kernel-initiator-test).
  - [ ] Repeat on a disposable Ubuntu VM and check a remote target with a non-default port.
  - [ ] Verify [UUID-based boot mounting](../validation.md#linux-client-preview-checks) separately from automatic login, including an unavailable target.

### Acceptance criteria

- [ ] **3.A** A new user can provision and connect a Windows disk without a shell or manual configuration edits.
- [ ] **3.B** The dashboard reflects live service, session, and storage state. The [validation plan](../validation.md) has evidence for every advertised capability.
