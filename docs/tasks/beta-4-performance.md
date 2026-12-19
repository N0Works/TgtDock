# TgtDock v0.1.0-beta.4 performance TASK checklist

## Document maintenance rules

- Track progress and resumption only. Keep tasks, acceptance criteria, current position, next action and short blockers.
- Replace stale status. Do not append a diary, logs, test results, review conversations, approval history, failed attempts or detailed designs. Link to separate evidence when needed.
- Keep only current permissions and restrictions. Do not carry approval into new work or add scope, criteria or record-keeping sections without confirmation.

## Progress rules

- Check subtasks immediately after work and verification. Require evidence for each acceptance criterion and all boxes before completing a TASK. Keep partial or blocked work open.
- Preserve preceding automated checks and the [specification](../spec.md). Resolve conflicts before expanding scope. Follow the [contributor checks](../../AGENTS.md) and update affected tests, documentation and translations for adopted changes.
- Start A at `v0.1.0-beta.3` (`d73e3e5`). Change one factor for B. Alternate repeated paired runs on the same verified disposable disk, controlling workload, cache preparation, instrumentation and connection changes. Record actual settings, individual results, sample sizes, throughput, latency distribution, CPU and traffic cost in [validation](../validation.md). Do not pool run percentiles or generalize from one host.
- Present each comparison and trade-offs to the user before adoption. A blocked or inconclusive trial is not a win. Commit only adopted, verified changes locally before advancing; otherwise retain A and exclude experimental code. Use the last accepted implementation as the next A. Never infer a decision from silence.

## Current position

**Decision rounds closed.** The isolated lab on port 3261 runs `6530972` without trial instrumentation: [4 KiB path](../validation.md#beta4-trial-5-immediate-reads), [transmit queue fix](../validation.md#queued-responses-after-nop-out) and [probe ACK](../validation.md#beta4-trial-1-ack-after-a-matching-probe-reply). CUBIC was deferred; the [smaller cap](../validation.md#beta4-trial-3-data-in-sizing), [eventfd](../validation.md#beta4-trial-4-tgt-io-completion-notification) and [worker polling](../validation.md#beta4-trial-6-bounded-worker-polling) were rejected. Reconfirm scope before additional work. Stability work moves to [beta.6](beta-6-stability.md).

## TASK 1. Investigate and mitigate intermittent 41 ms reads

- [ ] **TASK 1 complete**

### Subtasks

- [ ] **1.1** Verify the fixture and reproduce the tail with beta.3. Separate Windows completion, TGT processing, backing reads and TCP timing. Bound instrumentation overhead.
  - Trial 4 separated backing I/O, but diagnostic overhead in the original probe comparison was not independently bounded.
- [x] **1.2** Test a cause-specific change against A. Preserve read data, protocol ordering and idle behavior.
- [x] **1.3** Obtain the user decision and verify the resulting baseline before TASK 2.

### Acceptance criteria

- [x] **1.A** Compare reads at or above 40 ms per 100,000 reads, with raw counts, p99, p99.9, maximum and throughput. Distinguish correlation from a verified cause.
- [x] **1.B** Apply the decision and commit any adopted fix with its regression coverage. Leave no trial-only behavior enabled.

## TASK 2. Compare CUBIC with the existing TCP choices

- [ ] **TASK 2 complete**

Deferred: the Unraid trial exposes only Reno and BBR in both available and allowed lists, with BBR on the socket. Resume on a comparable host that already allows CUBIC. Do not change host policy.

### Subtasks

- [ ] **2.1** Verify allowed algorithms and actual socket state. Compare CUBIC separately with BBR and Reno where available without changing host policy.
- [ ] **2.2** Obtain the user decision and verify the resulting baseline before TASK 3.

### Acceptance criteria

- [ ] **2.A** Compare sequential tail latency and small random reads with fixed pulse policy. Confirm fallback and per-target isolation for any adopted change.
- [ ] **2.B** Apply the decision and commit any adopted change with coverage.

## TASK 3. Evaluate iSCSI transfer sizing

- [ ] **TASK 3 complete**

### Subtasks

- [x] **3.1** Verify negotiated receive and burst limits and actual Data-In segmentation. Test a single compliant sizing change with equivalent logins.
- [x] **3.2** Obtain the user decision and verify the resulting baseline before TASK 4.

### Acceptance criteria

- [ ] **3.A** Compare throughput, PDU counts and latency on small and large transfers. Verify bounds, sequence and byte correctness.
  - The rejected variant was not independently checked for every byte and DataSN. Keep it out of the product.
- [x] **3.B** Apply the decision and commit any adopted change with coverage.

## TASK 4. Evaluate TGT internal I/O processing

- [x] **TASK 4 complete**

### Subtasks

- [x] **4.1** Separate queue, worker and backing I/O time. Compare a targeted change at matched request sizes and depths.
- [x] **4.2** Obtain the user decision and verify the resulting beta.4 baseline.

### Acceptance criteria

- [x] **4.A** Compare small-read latency, throughput and CPU. Preserve disk identity, split boundaries, error reporting, flush and durability semantics without new privileges.
- [x] **4.B** Apply the decision and commit any adopted change with coverage. Confirm the integrated baseline against the original controls.

## TASK 5. Compare immediate cached reads

- [x] **TASK 5 complete**

### Subtasks

- [x] **5.1** Compare the existing worker path with bounded `RWF_NOWAIT` reads and measure actual hits and fallbacks.
- [x] **5.2** Obtain the user decision and verify the resulting baseline before trial 6.

### Acceptance criteria

- [x] **5.A** Compare client latency, throughput and CPU at matched loads. Check read contents and errors. Keep unsupported and incomplete reads on the worker path.
- [x] **5.B** Retain A unless explicitly adopted. Verify and locally commit any adopted change with regression coverage.

## TASK 6. Compare adaptive polling

- [x] **TASK 6 complete**

### Subtasks

- [x] **6.1** Compare sleeping workers with bounded active waiting after recent requests on the accepted baseline.
- [x] **6.2** Obtain the user decision and verify the final baseline.

### Acceptance criteria

- [x] **6.A** Measure latency, throughput, active and idle CPU, and verify fallback to sleeping without lost requests.
- [x] **6.B** Retain A unless explicitly adopted. Verify and locally commit any adopted change with regression coverage.
