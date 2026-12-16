# TgtDock contributor guide

TgtDock is a general-purpose, Docker-based iSCSI server and web dashboard built on TGT. The first client is Windows.

## Distribution and validation scope

- Distribute TgtDock through GitHub and Docker Hub. Users choose and configure their own Docker hosts. Unraid is one environment for hands-on validation, not a release target. Do not generalize its test results to other hosts.
- Unless the user explicitly requests otherwise, do not propose or track Unraid Community Applications registration, Unraid-specific release preparation, or unassisted Unraid installation testing as release requirements, blockers, or next steps. This rule takes precedence over conflicting entries in existing checklists, validation plans, and handoff notes.

## Verification

Run `cargo test --locked` and `cargo clippy --all-targets --locked -- -D warnings` on Linux. Use the Docker smoke tests in the validation plan for TGT changes. For the dashboard run `npm ci` and `npm run build` in `web/` with Node 24.

## Contributing

1. Read the [specification](docs/spec.md) and [current checklist](docs/tasks/initial-release.md). Discuss changes to scope, storage formats, or privileges before implementation.
2. Keep each pull request focused. Update the spec and [validation plan](docs/validation.md) when behavior changes. Add a regression test for each bug fix.
3. Describe the change, the checks you ran, and anything still unverified. For storage or networking changes, include relevant versions and the test setup without secrets or personal paths.

## Project rules

- Write repository documentation in English except for the Korean `README.ko.md`. Keep the two READMEs in sync. Use ISO 8601 UTC timestamps for recorded events.
- Keep disk I/O in TGT. Do not require privileged mode, host devices, the Docker socket, or host kernel configuration changes.
- Treat disk contents as user data. Never replace a missing image, shrink a disk, or delete data as part of unpublishing a target. Test only with disposable images.
- Validate paths and arguments at the API boundary. Never pass user input through a shell or log credentials.
- Do not claim support for an environment or mark a checklist item complete without evidence. Keep earlier automated checks passing.
