# Changelog

## Unreleased

TgtDock is a source preview for disposable test data. There is no published container image or stable release.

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
