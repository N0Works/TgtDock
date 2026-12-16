# TgtDock release handoff

## Document maintenance rules

- Keep this as a restart point, not a journal. Replace stale status, link evidence and keep the [release checklist](initial-release.md) authoritative.
- Do not store credentials, machine identifiers, private paths or transcripts here. Confirm decisions before changing scope.

## Progress rules

- Keep earlier regressions passing. Check off work only after verification. Resolve any conflict with the [specification](../spec.md) before proceeding.

## Resume here

**Disposable-data preview only.** Work on `tgtdock`, not its backup. Inspect `git status` and preserve the uncommitted changes. TASKs 1–3 cover the preview workflows. The [Windows GUI check](../validation.md#candidate-gui-trial) starts with an already deployed server. GitHub and Docker Hub are the distribution channels. Unraid results apply only to the tested configurations. The [current local pair](../validation.md#local-candidate-pair) passed local regression with host-neutral setup guidance and the corrected Docker security option. The [claim review](../validation.md#support-claim-review) applies only to preview scope. The new pair has not been deployed. See the [same-IP portal fix](../validation.md#windows-portal-identity). The trial environment has been removed. The Windows helper is distributed separately from the images. The operating instance still uses the earlier private build.

## Remaining work

The [two-VM Debian trial](../validation.md#two-vm-debian-integrity-trial) covers clean logout, reconnection and container recreation for both launch methods. Do not interpret the initial read error as a successful fault test. The VMs have been removed.

Confirm `compose.yaml` and this handoff are included in the reviewed changes. Run [CI and release checks](../validation.md#docker-hub-release-checks) on the reviewed revision before any approved publication.

Use fresh disposable fixtures and obtain approval before any new server-side work. Confirm zero sessions and active iSCSI connections on both ends before maintenance. Keep operating containers, disks, credentials, existing VMs and persistent registrations unchanged. No forced logout, LAN fault injection, host reboot, production deployment, Git commit, tag, push or registry publication.
