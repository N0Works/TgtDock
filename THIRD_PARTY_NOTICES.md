# Licensing and third-party notices

The [MIT license](LICENSE) applies to original TgtDock work, including the Rust management service, dashboard source, Windows helper and documentation. It does **not** relicense TGT, the TGT modifications listed below, third-party software, fonts, trademarks or third-party screenshots. These components retain their own terms.

## TGT (Linux SCSI target framework)

The container builds two separate executables, `tgtd` and `tgtadm`, from [fujita/tgt at f2b6215a74280b5bd97da6a766cb0538579d48c8](https://github.com/fujita/tgt/tree/f2b6215a74280b5bd97da6a766cb0538579d48c8). TGT is distributed under [GNU GPL version 2](LICENSES/GPL-2.0-only.txt). Upstream copyright and other file-specific notices remain in the source. The modified programs come without warranty.

TgtDock contributors license [the patch](docker/tgt.patch) and the headers included in TGT's backing store and TCP transport under **GPL-2.0-only**, not MIT:

- 2026-12-13 UTC: combined address and initiator ACL checks, single-session admission and CHAP input via stdin.
- 2026-12-14 UTC: [change tracking](docker/td_dirty.h), [maintenance handoff](docker/td_gate.h), [split storage](docker/td_parts.h), live capacity updates and management reporting.
- 2026-12-15 UTC: require an explicit iSCSI portal and fail TCP initialization instead of opening wildcard listeners when portal setup fails.
- 2026-12-17 UTC: optional [1 ms read pulse](docker/td_read_pulse.h) and [socket congestion control](docker/td_congestion.h), including per-target configuration and live changes through `tgtadm`, separate from connection health checks.
- 2026-12-25 UTC: [local events](docker/td_events.h) for backing-store errors and iSCSI connection close reasons, [split-boundary recovery](docker/td_redo.h), command barriers and block limits.
- 2026-12-26 UTC: admission evidence for engine recovery and control-socket peer checks, [client communication status](docker/td_link.h) and single-session handling.

The runtime image includes `/usr/share/doc/tgtdock/` with these notices, licenses, the [Dockerfile](Dockerfile), the patch and headers under `docker/`, and `tgt.tar.gz` (unmodified upstream archive, SHA-256 `f84ad111ea6f20f36311469b42c4afd913f02fdd842ea2d7f5f1ff31d9da15be`). To rebuild TGT offline from those source files with the build tools from the `tgt-build` stage installed, start in a writable copy of that directory:

```sh
mkdir tgt
cd tgt
tar xzf ../tgt.tar.gz --strip-components=1
cp ../docker/td_dirty.h ../docker/td_gate.h ../docker/td_parts.h ../docker/td_events.h ../docker/td_redo.h usr/
cp ../docker/td_read_pulse.h ../docker/td_congestion.h ../docker/td_link.h usr/iscsi/
patch --fuzz=0 -p1 < ../docker/tgt.patch
make -C usr -j4 tgtd tgtadm
```

Keep the corresponding source, build instructions and notices with any redistribution of these binaries. If you modify the build, update the distributed sources and dated change notices too.

## Windows desktop preview

The optional client uses GPUI, gpui-component and their Windows dependencies. `client/notices.py` collects the locked Windows dependency inventory and available license texts into `TgtDock-Client-Notices.txt`. Keep this file with the portable executable. The NSIS installer includes the same notices. The Windows build is separate from the Linux Rust graph below. The matching source image includes `client/` with its own lockfile, source, tests and packaging scripts. Review third-party distribution terms before public release.

## Dashboard dependencies

- React, React DOM and Scheduler: [MIT, Meta Platforms, Inc. and affiliates](LICENSES/React-MIT.txt).
- [Public Sans](https://github.com/uswds/public-sans), supplied by `@fontsource-variable/public-sans`: [SIL Open Font License 1.1](LICENSES/Public-Sans-OFL-1.1.txt).

The production npm graph in [web/package-lock.json](web/package-lock.json) contains React and React DOM 19.3.1, Scheduler 0.28.0 and Public Sans 5.3.1. Node and the web build tools are not installed in the runtime.

## Rust and native code

The runtime's `/usr/share/doc/tgtdock/rust/` includes `rustc.txt`, Rust's `COPYRIGHT-library.html`, `packages.tsv` (name, version and license expression) and license/notice files for the locked target graph, including build and test dependencies. The compiler and Cargo cache are not installed in the runtime. The matching source image contains checksum-verified `.crate` archives from [Cargo.lock](Cargo.lock).

- `aws-lc-rs` 1.20.0 and `aws-lc-sys` 0.48.0 include ISC, Apache, MIT and BSD terms. See the nested AWS-LC and Fiat notices, not just the Rust wrapper. Retain the separate notices for `ring` 0.17.14 as well.
- `libsqlite3-sys` 0.35.0 is MIT licensed. The build uses its bundled [public-domain SQLite](https://sqlite.org/copyright.html), not SQLCipher.
- Keep the additional BSD terms for `matchit`, Unicode terms for `unicode-ident` and the upstream MIT/Apache licenses shared by `asn1-rs` and its `asn1-rs-impl` 0.2.0 macro.

## Debian and corresponding source

Debian Bookworm supplies the base system, including glibc and `libgcc_s`. Keep `/usr/share/doc/<package>/copyright` and `/usr/share/common-licenses/`. The source build asks APT for **each exact installed source version**, including Debian changes. Missing versions must block publication; do not substitute a newer package. These components retain their own terms, including applicable GPL, LGPL and runtime exceptions.

For each published `ahhgo326/tgtdock:VERSION` on Docker Hub, provide `ahhgo326/tgtdock:VERSION-source` alongside it at no extra charge. Replace `VERSION` with the exact runtime tag (no `v`). To extract it without running code, use a new directory:

```sh
id=$(docker create ahhgo326/tgtdock:VERSION-source /unused)
docker cp "$id":/. .
docker rm "$id"
(cd debian && sha256sum -c SHA256SUMS)
```

`debian/` holds the package list, `.dsc` files and source archives for `dpkg-source -x`; `crates/` holds Cargo sources. `tgtdock/` contains the build context and TGT archive. TGT can also be rebuilt offline from the runtime as above. Preserve each source tag as long as its binary is available. Review changes to base packages, toolchains, bundled code and lockfiles before authorizing a new release. Redistributors must meet the applicable license and source obligations themselves.
