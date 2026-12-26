# Adaptive storage tiering — Beta X research

**Status: exploratory, unscheduled.** Beta X is a placeholder, not a commitment to beta.5 or any other release. This note does not change the storage contract or approve implementation. The next decision is whether the expected benefit justifies moving live disk data between storage locations.

## Proposal: make room during idle time

Use the storage location the operator already selects as the **primary** (typically NVMe or SSD). Optionally select a slower, larger **secondary** (typically HDD). Keep one iSCSI disk and one LUN. Prefer the primary for new allocations. During idle periods, move long-unused data to the secondary even when the primary has ample free space.

The aim is to have room ready **before** the next burst of writes. A fixed utilization threshold leaves very different amounts of headroom on different drives. Crossing it during a large installation also starts migration just when the client needs bandwidth. Judge success first by how quickly the client can resume work, not by how many bytes the mover transfers.

A conventional read cache starts with a backing copy and admits hot data into faster storage. Here the interesting decision is what to evict from the fast tier. **Both tiers hold authoritative data.** After a successful move and cleanup, the old copy is gone. Neither tier is disposable, and losing either can make the entire disk unavailable. Combined capacity is not redundancy or a guarantee of writable space.

For a game library, the goal is fast access to new installations and regularly played games without keeping the entire library on NVMe. TgtDock observes logical block requests, not game names or guest files. A game can span many regions, and unrelated files can share one region.

## What exists today

Repository baseline: `d73e3e5`.

| Existing behavior | Implication for tiering |
| --- | --- |
| [Split placement](../../src/parts.rs) distributes newly created parts according to available space. Growth appends parts without moving old ones. | Multiple locations already work, but the first location is not a fast-tier policy. An ordinary split disk should not silently start migrating. |
| The [split format](../spec.md#split-images-preview) records ordered locations, keys, sizes and inodes. Parts are sparse, with sizes of 1, 4, 16 or 64 GiB and a limit of 4,096 parts. | A whole part is a natural first unit to study. A small hot range can pin a large cold part. At 1 GiB per part, the current ceiling is 4 TiB per disk, less if growth leaves short parts. |
| [TGT range I/O](../../docker/td_parts.h) resolves offsets, holds file descriptors and verifies file identity. [Online expansion](../spec.md#online-split-expansion-preview) preserves the existing prefix. | TGT can observe access patterns. Renaming a file or changing SQLite alone cannot switch an active part safely. Append-only growth does not solve replacement. |
| [Incremental maintenance](../../src/incremental.rs) caches fingerprints; [dirty tracking](../../docker/td_dirty.h) marks writes and UNMAP. | Neither measures read popularity. Heat history can be disposable; the authoritative location map cannot. |

**Fast-first placement is not fast-first writing.** The guest can reuse a logical address already assigned to the HDD, including a previously unwritten hole in a sparse part. Writing there directly is simpler but may be slow. Redirecting every write to NVMe would require finer-grained mapping and a separate recovery design. Also investigate what happens when the virtual disk is larger than the primary at creation time.

## Which data moves?

- **Eligibility:** Start by testing 30 days without a client read or write, regardless of utilization. Exclude maintenance and migration I/O. Require adequate observation history: a new disk or lost counters do not establish 30 days of inactivity. Recheck eligibility before copying a queued candidate.
- **Order:** Compare oldest access first with a decaying score that favors keeping data used across many time windows. Track reads and writes separately, discount one-off sequential scans in the score and measure the cost of collecting statistics without a database write per request.
- **Return to the primary:** Compare demotion alone with selective promotion after repeated use. A single antivirus pass, backup or game verification should not pull the entire disk back. Discourage immediate round trips.
- **Capacity protection:** A burst can fill the primary before any data qualifies or faster than the secondary can drain it. Protect both tiers independently. Study an absolute or workload-based headroom target as a fallback, not as the normal trigger. Low space does not authorize unsafe moves.

## When and how fast does it move?

The proposed scheduler distinguishes two kinds of idle time. The windows and chunk sizes below are **experimental values**, not defaults. A chunk is one copy request, not a limit on the amount moved during an idle period.

| Mode | Example entry condition | Copy strategy | Stop issuing copies when |
| --- | --- | --- | --- |
| Online idle | Session connected, no client data I/O for 5 minutes | Small 1–4 MiB chunks with minimal outstanding I/O; prioritize responsiveness | Client I/O arrives |
| Offline idle | No session for 10 minutes after verified disconnect | Larger 16–64 MiB chunks for bulk work; prioritize throughput | A client starts reconnecting |

TgtDock can observe sessions, not PC power. A network interruption can resemble shutdown. Unknown session or I/O state blocks migration. An active client takes priority, and another disk sharing the same storage may still be busy. [Current session checks](../../src/engine.rs) require no active session; [idle selection](../../src/idle.rs) alone cannot identify connected inactivity. Online idle needs TGT-side activity observation.

Copy consecutive chunks as fast as storage allows while eligible work and idle time remain. Do not impose a fixed bandwidth cap, a total byte quota per idle period or a forced pause between chunks. One HDD wake-up can serve many moves before the drive goes idle again. Check for client activity between submissions and bound outstanding I/O so that queued work cannot build up. On activity, stop submitting immediately, yield to the client and requalify for idle before resuming. Already submitted I/O and syncs may still take time. Test contention with other workloads before deciding whether throttling is necessary.

## Keep three units separate

| Unit | Example | What it controls |
| --- | --- | --- |
| Placement unit | 1 GiB split part | Smallest range that can change authoritative location with today's layout |
| Access measurement region | 64 MiB | Where hot and cold accesses occur within a part |
| Transfer chunk | 4 MiB online, 64 MiB offline | How much work is submitted before checking for interruption again |

A small chunk lets copying pause mid-part; it does not make that range independently movable. A cancellation check is not a durable recovery checkpoint. Do not require a SQLite update or sync per chunk. Compare whole-part placement with simulated 256 MiB and 64 MiB placements before considering a new format.

## Safety constraints for any prototype

The [isolated interruption trial](../validation.md#isolated-interruption-and-recovery-trial) filled only the secondary location. A 128 KiB write across a part boundary failed after changing the first 64 KiB but not the second. This was a split-write test, not a migration test. It illustrates why free space on the other tier cannot guarantee a safe write.

Neither idle mode grants exclusive access. A published disk with no session can still accept a login. Start safety trials with **unpublished, exclusively held disks**. Before attempting published offline-idle moves, prove that a reconnect preempts copying and cannot race a mapping switch. A candidate exclusive-access protocol is:

1. Verify the source identity, destination mapping, available capacity and absence of conflicting maintenance or recovery. Persist the move intent and both identities before copying.
2. Copy to a new private destination, preserve sparse holes, sync the file and directory, then verify content and identity. Keep the source intact.
3. Durably commit the new authoritative mapping. Reopen and verify it before considering source cleanup. Never infer which copy is current from timestamps alone.
4. Inject interruption at every transition, including cleanup and repeated recovery. Before commit the source remains authoritative; after commit a missing destination must not cause silent fallback to a potentially stale source. Preserve evidence and block publication on ambiguity.

During an interrupted copy, keep the source authoritative and the partial destination private. If a client overwrites or unmaps an already copied range, recopy or reconcile it before switching. If change tracking is incomplete, restart the copy rather than trust a stale destination. Existing deduplication dirty maps are not proof of correctness for this handoff. Test writes, UNMAP, flushes and FUA during copying, interruption, resume and final cutover. The final check and mapping switch must exclude racing writes and prevent old descriptors from serving stale data.

[Btrfs sharing](../spec.md#btrfs-block-maintenance-preview) and proposed reflink snapshots complicate capacity accounting. Shared extents can remain allocated after migration, while the destination consumes a fresh copy. Measure actual primary space recovered separately from logical bytes moved and destination space consumed. Check snapshot restore, identity baselines and deduplication history across moves. Review capacity protection, boundary-write recovery and restart safety before any destructive trial; do not assume planned stability work has shipped.

## Research before implementation

Start with no-movement trace replay. Compare static placement, the old pressure-only proposal (start at 85%, stop at 70%) and proactive idle demotion with and without selective promotion. Include different primary sizes, a large installation, a returning game, a full scan, sustained writes, guest block reuse, an always-connected client and overnight disconnects. Estimate opportunities in each idle mode, headroom before bursts, fast-tier read share by requests and bytes, migration volume and round trips. Replay cannot establish actual latency or reclaimed capacity.

**Primary performance test:** On disposable storage, compare first client I/O latency after activity resumes against the same workload without migration. Measure the distribution, including p95 and p99, separately for connected clients and reconnects. Record time to stop new submissions, time to drain outstanding work and reconnect delay. Trigger returns mid-chunk, during sync and at cutover. Vary chunk size and queue depth; include a busy neighboring disk.

Also measure foreground throughput, overnight migration progress, HDD wake-ups, SSD writes, physical space recovered and crash recovery. Reject a policy that improves read share but causes unacceptable stalls, churn or unsafe capacity pressure. Decide separately whether to support existing split images, how to expose the two locations and whether smaller regions justify a new format. Do not convert existing RAW disks in place.

## Related designs

- [Microsoft ReFS mirror-accelerated parity](https://learn.microsoft.com/en-us/windows-server/storage/refs/mirror-accelerated-parity) rotates colder data out of a faster region under space pressure in 64 MiB units. Its resiliency model and filesystem control do not transfer to TgtDock.
- [Unraid primary and secondary storage](https://docs.unraid.net/unraid-os/using-unraid-to/manage-storage/shares/) offers a familiar location and Mover model at the share/file level. TgtDock would make decisions within one virtual disk, independent of the Docker host platform.
