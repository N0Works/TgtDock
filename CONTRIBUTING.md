# Contributing to TgtDock

Start with the [specification](docs/spec.md) and [open validation work](docs/tasks/initial-release.md). Discuss storage formats, privileges or compatibility changes before implementing them. For a security issue, use [private reporting](SECURITY.md), not a public issue or pull request.

## Local checks

Run the checks relevant to your change from the project root. Use a Linux host for the Rust service, with a C compiler, CMake, Rust 1.91.1, rustfmt and Clippy. The dashboard uses Node.js 24 and npm.

```sh
cargo fmt --all -- --check
cargo test --locked
cargo clippy --all-targets --locked -- -D warnings
(
  cd web
  npm ci --ignore-scripts --no-audit --no-fund
  node --test test/*.test.mjs
  npm run build
)
```

- Run `pwsh -NoProfile -File windows/test.ps1` for the Windows helper. It uses mocks; do not replace them with live disk operations.
- For storage, TGT or container changes, run the [engine](docs/validation.md#local-engine-smoke-test) and [API](docs/validation.md#local-api-test) tests. They use disposable containers. Never point test scripts at existing storage. The ignored Btrfs test needs a dedicated disposable filesystem.
- For UI changes, check English and Korean, keyboard navigation and a 390 px viewport. Use synthetic data and original TgtDock UI only. Do not add Windows screenshots to the product.
- Check [CI](.github/workflows/ci.yml) for the automated subset. It does not test a real Unraid server, Windows sessions or power loss.

## Pull requests

Keep the change focused. Include a regression test for a bug fix. Update the specification and [validation plan](docs/validation.md) when behavior changes. Document user-visible changes in [Unreleased](CHANGELOG.md). Keep the [English](README.md) and [Korean](README.ko.md) READMEs in sync. Write all other documentation in English. Use ISO 8601 UTC for event timestamps.

Never commit real configuration, disk images, credentials, hostnames or private logs. Review the author and committer addresses before sharing history; use your [GitHub noreply address](https://docs.github.com/en/account-and-profile/reference/email-addresses-reference) if needed. Changing Git settings does not hide earlier commits.

Submit only work you have the right to contribute. The application is MIT licensed; TGT patches and headers are GPL-2.0-only. Preserve upstream notices, add dated modification notices and update [third-party notices](THIRD_PARTY_NOTICES.md) when dependencies or distribution terms change.
