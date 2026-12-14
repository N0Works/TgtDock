# Licensing and third-party notices

The [MIT license](LICENSE) applies to original TgtDock work, including the Rust management service, dashboard source, Windows helper and documentation. It does **not** relicense TGT, the TGT modifications listed below, third-party software, fonts, trademarks or third-party screenshots. These components retain their own terms.

## TGT (Linux SCSI target framework)

The container builds two separate executables, `tgtd` and `tgtadm`, from [fujita/tgt at f2b6215a74280b5bd97da6a766cb0538579d48c8](https://github.com/fujita/tgt/tree/f2b6215a74280b5bd97da6a766cb0538579d48c8). TGT is distributed under [GNU GPL version 2](LICENSES/GPL-2.0-only.txt). Upstream copyright and other file-specific notices remain in the source. The modified programs come without warranty.

TgtDock contributors license [the patch](docker/tgt.patch) and the three headers included in TGT's backing store under **GPL-2.0-only**, not MIT:

- 2026-12-13 UTC: combined address and initiator ACL checks, single-session admission and CHAP input via stdin.
- 2026-12-14 UTC: [change tracking](docker/td_dirty.h), [maintenance handoff](docker/td_gate.h), [split storage](docker/td_parts.h), live capacity updates and management reporting.

The runtime image includes `/usr/share/doc/tgtdock/` with these notices, licenses, the [Dockerfile](Dockerfile), the patch and headers under `docker/`, and `tgt.tar.gz` (unmodified upstream archive, SHA-256 `f84ad111ea6f20f36311469b42c4afd913f02fdd842ea2d7f5f1ff31d9da15be`). To rebuild TGT offline from those source files with the build tools from the `tgt-build` stage installed, start in a writable copy of that directory:

```sh
mkdir tgt
cd tgt
tar xzf ../tgt.tar.gz --strip-components=1
cp ../docker/td_*.h usr/
patch --fuzz=0 -p1 < ../docker/tgt.patch
make -C usr -j4 tgtd tgtadm
```

Keep the corresponding source, build instructions and notices with any redistribution of these binaries. If you modify the build, update the distributed sources and dated change notices too.

## Dashboard dependencies

- React, React DOM and Scheduler: [MIT, Meta Platforms, Inc. and affiliates](LICENSES/React-MIT.txt).
- [Public Sans](https://github.com/uswds/public-sans), supplied by `@fontsource-variable/public-sans`: [SIL Open Font License 1.1](LICENSES/Public-Sans-OFL-1.1.txt).

## Before distributing an image

This is a source preview, not a complete license inventory for a binary release. Check the exact [Cargo](Cargo.lock) and [npm](web/package-lock.json) dependency versions, bundled native code, Rust runtime and base image for the target architecture. Retain applicable notices and meet source-distribution obligations. Debian package notices are under `/usr/share/doc/<package>/copyright` in the image. Do not publish a binary release until its dependency and source review is complete.
