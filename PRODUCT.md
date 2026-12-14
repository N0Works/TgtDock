# TgtDock

## Platform

Web dashboard served over HTTPS from one Unraid Docker container. Windows is the first iSCSI client. Debian and Ubuntu with Open-iSCSI are preview clients. Debian 13 has been exercised on VM loopback; Ubuntu and remote Linux connections are not yet verified. The primary user is a NAS administrator, not a storage protocol specialist.

## Workflow

Open the dashboard to see which PC is using each disk, how much space it has allocated, and which storage locations need attention. Create on a mapped path, authorize one client, and use the displayed portal and target on the authorized PC. Keep destructive actions separate from disconnecting. Do not suggest that logical free space is guaranteed physical capacity.

## Stack

The UI framework was delegated. Use React and TypeScript with the Rust API. Keep assets local, use native keyboard controls, and preserve readable status text on narrow screens. See [the specification](docs/spec.md) for runtime constraints.
