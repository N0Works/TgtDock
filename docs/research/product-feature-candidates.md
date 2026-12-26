# TgtDock product feature candidates

**Status: exploratory, unscheduled.** These ten ideas are not release commitments or changes to the [storage contract](../spec.md). The proposed ranking excludes the beta.5 stability work. It reflects expected user benefit and reuse across features, not benchmark results or confirmed engineering estimates. Repository baseline: `d73e3e5`.

The [product goal](../../PRODUCT.md) is to let a server administrator manage a remote disk without becoming an iSCSI specialist. Keep disk I/O in TGT, preserve the unprivileged Docker deployment and keep basic operation independent of any desktop companion.

## Suggested research order

| Rank | Candidate | Effort | User value | Reuse across features |
| ---: | --- | --- | --- | --- |
| 1 | Performance and bottleneck diagnostics | Medium | Very high | Very high |
| 2 | Disk relocation and storage evacuation | High | Very high | Very high |
| 3 | Instant clone | Medium | Very high | Very high |
| 4 | Read-only snapshot browsing | Medium–high | Very high | High |
| 5 | Incremental backup and recovery | Very high | Very high | Very high |
| 6 | Space reclamation diagnostics | Medium | High | High |
| 7 | PC handoff | Medium–high | High | Medium |
| 8 | Storage runway forecast | Medium | High | High |
| 9 | Optional Windows companion | High | High | Very high |
| 10 | Disk prewarming | Very high | Unproven | High |

Start with diagnostics to measure changes, manual relocation to prove safe data movement, and cloning to test the value of independent writable copies. These are separate investigations, not a requirement to ship them together.

## 1. Performance and bottleneck diagnostics

An administrator investigating intermittent stalls needs to know whether changing [read pulse](../spec.md#read-pulse-experimental-default-off) or [TCP congestion control](../spec.md#tcp-congestion-control) helped. Show per-disk read/write throughput, IOPS and latency distributions, including p95, p99 and peak latency over a selected interval.

Measure TGT request handling and backing-store I/O separately. Correlate stalls with maintenance and network indicators, but do not label unexplained server time as network latency. Compare against client-side timings and measure collection overhead. Reuse the instrumentation for access-pattern studies and first-I/O latency after idle migration.

## 2. Disk relocation and storage evacuation

An operator replacing an SSD should be able to find every RAW disk and split part that depends on it, preview destination capacity and move the data without manually editing image files. Moving one disk, draining an entire location and rebalancing after adding storage are variants of the same operation.

Prove an exclusive, unpublished move first. Preserve the logical disk identity, journal the intent, copy and verify the destination, then commit the new mapping before retiring the source. Interrupt every phase and verify that restart never publishes a mixed layout. Report remaining dependencies, including snapshots, before indicating that a location can be removed.

Prefer this investigation before [adaptive storage tiering](adaptive-storage-tiering.md). Automatic placement needs the same safe move and recovery procedure, plus separate protection against concurrent client writes.

## 3. Instant clone

Create independent writable disks from a prepared game library, development environment or pre-update state. Restoring a snapshot rolls a disk back; cloning creates a new disk without changing the original. On compatible storage, reflinks can initially share extents and allocate new space as each copy changes.

Start with a consistent offline source and verify reflink support for every part. Give each clone its own target, serial and access policy. Test write isolation, shared-space reporting, exhaustion during copy-on-write and deletion in different orders. New TGT identifiers do not change guest partition or filesystem identifiers; test collisions before offering same-PC attachment. A clone sharing storage is not an independent backup.

## 4. Read-only snapshot browsing

Recover one file from yesterday without rolling back today's disk. Expose a verified snapshot as a separate read-only target so the client can browse it without TgtDock parsing NTFS or other guest filesystems.

Enforce read-only access in the storage path, including rejection of writes and UNMAP. Verify that the snapshot stays unchanged. Test duplicate disk identifiers and volumes that require journal replay before mounting. If same-PC browsing fails, compare a separate recovery PC with a disposable writable clone. Never modify the original snapshot to make it mountable.

## 5. Incremental backup and recovery

After a full backup, copy only changed ranges to independent storage. Support verification, point-in-time recovery and restoration into a new unpublished disk. Investigate taking a consistent snapshot first so normal use can resume during the longer transfer. Distinguish crash consistency from application consistency.

The [incremental deduplication cache](../../src/incremental.rs) is disposable and cannot prove complete backup coverage. Account for writes, discarded ranges, growth and interrupted backup chains. Fall back to a verified full baseline if change history is uncertain. Restore into an isolated environment and compare data and layout; a successful copy alone does not demonstrate recoverability. Protect any configuration secrets separately.

## 6. Space reclamation diagnostics

Explain why deleting 300 GB in Windows may not return 300 GB to the server. Extend the [existing capacity distinctions](../spec.md#capacity-and-dashboard) into a diagnostic path: sparse allocation, hole punching, LUN provisioning, observed UNMAP requests, image allocation changes and actual free-space changes.

Test with and without shared extents and snapshots. Report the last observed request and requested bytes separately from recovered space. Mark attribution unknown when the filesystem or other writers prevent a reliable measurement. A successful capability probe is not evidence of end-to-end reclamation.

## 7. PC handoff

Let an administrator preregister a desktop and laptop, then transfer use of one disk without copying it. Preserve the [single-writer rule](../spec.md#disk-and-target-lifecycle): require a clean client volume release and logout, verify the old session is gone, then switch access to the selected PC. Do not use routine forced logout.

Test a network interruption during handoff, automatic reconnection by the old PC and a failed policy update. An absent session alone does not prove that the client flushed and unmounted the volume. If release or ownership is uncertain, block the handoff rather than admit another writer.

## 8. Storage runway forecast

Estimate days of headroom from recent physical free-space trends per storage location. Show the observation window and recent growth alongside the estimate. Suppress a depletion date when history is insufficient or growth is not sustained.

Replay burst writes, mass deletion, snapshot retention and unrelated host activity. Avoid double-counting shared storage. Forecasts may inform tiering headroom, but they are neither reservations nor substitutes for low-space protection.

## 9. Optional Windows companion

Explore a lightweight client that extends the [PowerShell helper](../../windows/TgtDock.ps1), which currently offers `Refresh` and `CheckLogout`. Candidates include connection management, safe release, rescans after growth, TRIM diagnostics, maintenance notices and client-side latency measurement. Client evidence could also improve PC handoff and idle detection.

Compare a small extension of the helper with an installed application before accepting ongoing packaging and update costs. Define the minimum permissions and credential handling required. Test shutdown and interrupted logout without promising a clean release after power loss. Keep existing manual connection paths available.

## 10. Disk prewarming

If the same regions are read soon after most connections, compare retaining them on the fast tier with selectively reading them ahead. This is distinct from promoting data after repeated demand: prewarming predicts the next request and can compete with it.

Replay connection traces against a no-prefetch baseline before issuing speculative I/O. Measure useful bytes, wasted reads, HDD wake-ups, cache displacement and time to complete the first foreground workload. Reject the policy if prediction overhead or tail latency outweighs the benefit.

## How the investigations connect

- **Data protection:** Offline snapshots could provide stable source data for clones, read-only browsing and independent backups. Each still needs its own recovery tests.
- **Placement:** Manual relocation proves the move procedure. Rebalancing and tiering add decisions about which data should move and when.
- **Measurement:** Diagnostics establish a baseline. Access history and capacity trends can then inform tiering and, only if justified by measurements, prewarming.
- **Client coordination:** A companion could improve handoff and end-to-end timing, but server safety must not depend on a cooperative client.
