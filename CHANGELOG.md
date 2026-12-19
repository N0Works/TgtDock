# Changelog

## Unreleased

## v0.1.0-beta.5 — 2026-12-19

- Choose whether each iSCSI disk [reports itself as an HDD or SSD](docs/validation.md#reported-disk-type) without disconnecting clients. The default is HDD. This setting does not change the backing storage or disk contents.
- Show how to open iSCSI Initiator and start the Microsoft iSCSI service in the dashboard and Windows setup instructions.

## v0.1.0-beta.4 — 2026-12-17

- Fix a [stall after a connection check](docs/validation.md#queued-responses-after-nop-out) that could delay a queued iSCSI response until the next probe.
- Ask Linux for a [prompt TCP acknowledgement](docs/validation.md#beta4-trial-1-ack-after-a-matching-probe-reply) only when the reply matches an outstanding probe on the same connection.
- Let TGT complete eligible [4 KiB reads](docs/validation.md#beta4-trial-5-immediate-reads) directly from the Linux page cache on single RAW files. Workers still handle incomplete reads, cache misses and split disks.

## v0.1.0-beta.3 — 2026-12-17

- Add per-disk [TCP congestion control](docs/validation.md#tcp-congestion-control). Keep the host algorithm by default or opt in to Reno or BBR where allowed. Live changes require no reconnect or host sysctl changes.
- Add an opt-in 1 ms iSCSI [read pulse](docs/validation.md#read-pulse) for intermittent read stalls. The server default is off unless `TGTDOCK_READ_PULSE=1`. Override it per disk in the dashboard without reconnecting. The normal connection timeout is unchanged.

## v0.1.0-beta.1 — 2026-12-16

This preview is for disposable test data only. It is not a stable release.

### Added

- Docker Run and Compose instructions for Linux x86-64 hosts with separate persistent configuration and disk directories.
- A SHA-256 fingerprint of the dashboard's TLS certificate in the container log for first-use verification.
- [Two-VM Debian validation](docs/validation.md#two-vm-debian-integrity-trial) of file integrity after clean logout, reconnection and container recreation, including the limits of the test.

### Fixed

- TGT now refuses to start if the requested iSCSI portal cannot bind instead of falling back to a wildcard listener.
- The Windows helper checks the exact target IQN, IPv4 address and port and stops when it cannot verify a unique portal.
- English and Korean dashboard instructions now explain container recreation when changing `SETUP_CODE`, address selection behind NAT and the offline expansion procedure for Linux.

## v0.1.0-alpha.1 — 2026-12-15

First preview with versioned runtime and corresponding source images on Docker Hub.

### Added

- Unraid template and non-privileged container with a Rust management service, SQLite configuration and TGT data path.
- Docker Hub release workflow for versioned x86-64 runtime and corresponding source images, with license inventories and pre-publication checks.
- English and Korean dashboard for creating, publishing, expanding and monitoring file-backed disks, with separate actions for unpublishing and permanent deletion.
- One authorized client per disk, initiator IQN and IPv4 checks, CHAP authentication and a Windows discovery and logout helper.
- Linux Open-iSCSI connection and startup guidance, with Debian 13 loopback validation.
- Experimental split images, append-only online expansion and idle Btrfs block deduplication. See the [validation plan](docs/validation.md) for tested conditions and limitations.

### Changed

- Replaced Windows screenshots with localized menu paths and field instructions. The dashboard retains the two synthetic Linux examples.
- Bundled TGT source, modifications, build recipe and license texts in the runtime. See [distribution requirements](THIRD_PARTY_NOTICES.md).
