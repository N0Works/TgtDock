# TgtDock v0.1.0-beta.6 stability TASK checklist

## Document maintenance rules

- Use this checklist to track progress and resume work, not as a work diary or execution log.
- Keep only work items, acceptance criteria, the current position, the next action, and brief blockers.
- Replace stale status instead of appending a history of changes.
- Do not include logs, test result lists, review conversations, approval history, failed attempts, or detailed designs. Link to separate documents when needed.
- Keep current permissions and restrictions brief. Do not carry prior approval into a new scope.
- Do not add record-keeping sections, work scope, or acceptance criteria without confirming scope changes with the user.

## Progress rules

- Check each subtask immediately after implementation and verification. Check each acceptance criterion against evidence. Mark a TASK complete only when all its subtasks and criteria pass. Never count partial or blocked work as complete.
- Keep the [earlier automated checks](initial-release.md) and tests from every preceding TASK passing. Follow the [contributor checks](../../AGENTS.md) for affected code. Keep the [specification](../spec.md), [validation plan](../validation.md), both READMEs and English/Korean UI in sync with behavior. Resolve conflicts with the spec before expanding implementation.
- All eight areas A–H belong to beta.6. Numbers indicate implementation order; letters identify the requested areas. Completing this preview does not certify a stable release.
- Keep disk I/O in TGT. Preserve the unprivileged Docker runtime, storage identity checks, ACLs, CHAP, single-writer admission and clean shutdown. Never interpret unknown session state as idle.

## Current position

**Local implementation and isolated WSL checks complete; external checks pending.** Next: rerun the Docker smoke tests once Docker Desktop is available. Do not start it without explicit authorization. TASK 4.3 needs a disposable host-stop fixture, TASK 6.2 needs real client checks, and TASK 8 needs a supported Reflink filesystem for real CoW and recovery trials. See [validation](../validation.md#offline-snapshot-protocol).

**Scope:** Implement TASKs 1–8 in order. Local isolated disposable fixtures only. Leave checks requiring separate servers or real clients open. Do not disturb operating disks, existing test sessions or host networking. No release, push or deployment is authorized by this checklist.

## TASK 1. G — Disk errors and local alerts

- [x] **TASK 1 complete**

### Subtasks

- [x] **1.1** Define and verify per-disk read, write, flush and reclaim failure reporting from TGT, including affected storage, error category, count and last occurrence in ISO 8601 UTC.
- [x] **1.2** Surface capacity, session, image, shutdown and engine events in the dashboard and container logs. Retain bounded, restart-safe event history locally. No external webhooks.
- [x] **1.3** Exercise repeated failures, recovery, unavailable event storage and restart. Verify credentials and disk contents never enter alerts.

### Acceptance criteria

- [x] **1.A** An injected write failure remains a failed client operation and is identifiable on the correct disk after restart. A telemetry failure cannot turn it into success or block unrelated I/O.
- [x] **1.B** Operators can distinguish a normal logout, lost session, storage fault and engine outage without inspecting raw logs. Repeated alerts cannot exhaust storage.

## TASK 2. A — Capacity protection and emergency reserve

- [x] **TASK 2 complete**

### Subtasks

- [x] **2.1** Define and test staged low-space warnings, critical limits and recovery thresholds for each backing store. Account for thin provisioning, shared capacity and the placement of every split part.
- [x] **2.2** Block unsafe creation and growth before allocation. Verify that overcommit confirmation cannot bypass critical limits and that unknown capacity is not reported as free.
- [x] **2.3** Allocate and verify a private, physically backed recovery reserve. Test safe release, restart and replenishment without consuming the last free blocks or deleting user data.

### Acceptance criteria

- [x] **2.A** Filling one disposable location triggers the correct alerts and restrictions even when another has free space. No forced disconnect or surprise read-only switch occurs.
- [x] **2.B** Reserve release makes measurable recovery space available on supported storage. Failed allocation, release or replenishment is visible; no guarantee is made for metadata exhaustion or competing writers.

## TASK 3. B — Recover writes across split boundaries

- [x] **TASK 3 complete**

### Subtasks

- [x] **3.1** Reproduce the [partial boundary write](../validation.md#isolated-interruption-and-recovery-trial). Validate all affected parts and available allocation before modifying any part.
- [x] **3.2** Protect cross-part writes with durable recovery information. Verify ordering with overlapping writes, WRITE SAME, UNMAP, FLUSH, FUA and online growth. Do not journal all ordinary writes.
- [x] **3.3** Inject full storage, short writes, sync failures and interruption before, during and after a boundary write and its recovery. Repeat recovery with incomplete or corrupt recovery information.

### Acceptance criteria

- [x] **3.A** Verify both sides of each boundary and unrelated data by readback. A recovered request has a consistent old or new result respecting acknowledged durability; never report a partial write as successful.
- [x] **3.B** If consistency cannot be established, preserve evidence and block unsafe access and republication for review. Recovery is repeatable and never replays against a replaced image.

## TASK 4. D — Unclean shutdown and restart safety

- [ ] **TASK 4 complete**

### Subtasks

- [x] **4.1** Distinguish a clean stop from a crash, missing shutdown evidence or interrupted recovery. Integrate this with existing session draining and Docker stop-timeout warnings.
- [x] **4.2** Before restoring exports, verify configuration integrity, storage and image identities, sizes, split membership, unfinished operations and TASK 3 recovery state.
- [ ] **4.3** Test clean shutdown, process termination, interrupted restart and an isolated abrupt host-stop scenario. Distinguish process failure from power-loss evidence.

### Acceptance criteria

- [x] **4.A** Only previously published, verified targets return automatically. Missing or inconsistent state cannot trigger fresh initialization, replacement files, resumed deletion or an unintended export.
- [x] **4.B** Previously flushed patterns survive supported recovery cases. Uncertain writes are reported for review, not declared durable. A disk-local fault does not block independently verified disks.

## TASK 5. H — Engine health and bounded automatic recovery

- [x] **TASK 5 complete**

### Subtasks

- [x] **5.1** Monitor the private TGT process, control channel and expected portal independently of dashboard polling. Add a non-mutating Docker health check and distinguish engine failure from a single degraded disk.
- [x] **5.2** Apply TASK 4 checks before automatic recovery. Require confirmed old-process exit, exclusive control and verified target intent. Bound retries and stop on ambiguity, repeated failure or intentional shutdown.
- [x] **5.3** Test child exit during active I/O, a hung control channel, port conflicts, repeated crashes and recovery racing a normal shutdown.

### Acceptance criteria

- [x] **5.A** A responsive web server cannot mask a failed engine. Health checks do not restart services, create sessions or expose secrets.
- [x] **5.B** A recoverable failure restores verified targets exactly once with original access rules. No competing daemon, duplicate writer, restart loop or automatic admission with unresolved writes is possible in the tested cases.

## TASK 6. C — Network interruption and reconnection

- [ ] **TASK 6 complete**

### Subtasks

- [x] **6.1** Distinguish idle, unresponsive, disconnected and reconnected clients. Verify last confirmed communication and abnormal session events without treating dashboard polling or read pulses as liveness replies.
- [ ] **6.2** Exercise isolated link interruptions of 1, 5, 15, 30 and 60 seconds during reads and writes, abrupt initiator restart and simulated switch loss. Check Windows recovery separately from loopback and Linux initiator behavior.
- [x] **6.3** Verify short-stall survival, stale-session expiry, reconnect identity and post-reconnect data with read pulse enabled and disabled and supported TCP policies.

### Acceptance criteria

- [x] **6.A** Each scenario distinguishes session survival, clean recovery, client intervention or unresolved I/O. No replacement writer is admitted while the original session is still active.
- [x] **6.B** Target IQN, LUN and serial remain stable. Flushed data matches, uncertain writes remain explicit, and no recovery depends on host-wide TCP changes or forced logout.

## TASK 7. E — Offline data integrity checks

- [x] **TASK 7 complete**

### Subtasks

- [x] **7.1** Establish and verify persistent block checksums for unpublished, inactive RAW and split disks. Validate exclusive access, image identity and complete coverage, including holes and part boundaries.
- [x] **7.2** Distinguish expected writes, trim, growth and restore from unexpected changes. Treat missing, invalid or interrupted baselines as unverified; never silently replace them on a mismatch.
- [x] **7.3** Test altered bytes, missing parts, stale checksums, cancellation and conflicting maintenance. Report affected ranges and scan completeness without modifying source data.

### Acceptance criteria

- [x] **7.A** A controlled same-size corruption is detected against a trusted baseline on both formats. A changed or incomplete baseline cannot produce a clean result.
- [x] **7.B** Checks do not run on published or connected disks. Detection is not presented as automatic repair or proof of guest filesystem consistency.

## TASK 8. F — Offline Reflink snapshots and restore

- [ ] **TASK 8 complete**

### Subtasks

- [ ] **8.1** Verify exclusive offline access, capacity and Reflink support for the RAW image or every split part. Refuse unsupported layouts without falling back to full copies.
- [ ] **8.2** Create, list, verify and explicitly delete complete snapshot sets. Protect managed snapshots from orphan cleanup and conflicting maintenance. Explain shared space, future copy-on-write costs and why snapshots are not backups.
- [x] **8.3** Require explicit disk and snapshot confirmation for offline restore. Validate the complete set before replacement, reconcile image identities and check TASK 7 baselines. Leave the disk unpublished for review.
- [ ] **8.4** Exercise independent writes, missing or altered parts, capacity exhaustion and interruption at creation, restore and deletion. Verify safe restart with TASK 4 and TASK 5 enabled.

### Acceptance criteria

- [ ] **8.A** Restored RAW and split data match the selected snapshot after intervening writes. Restoration preserves target identity and access policy without shrinking a disk or modifying unrelated images.
- [ ] **8.B** Partial snapshots cannot be selected. Failed or interrupted restore retains a recoverable original or blocks access for review; no mixed generation is published. Deleting a snapshot leaves current data intact.
