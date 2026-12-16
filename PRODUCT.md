# TgtDock

## Platform

TgtDock runs a file-backed iSCSI server and an HTTPS dashboard in a single Docker container. Users choose their Linux Docker host and storage. Distribute the project through GitHub and versioned `linux/amd64` images on Docker Hub. Unraid is one validation environment, not a runtime dependency. Windows is the first iSCSI client. Debian and Ubuntu with Open-iSCSI are preview clients. The Debian 13 VM used loopback. An Ubuntu 24.04 VM connected to a separate Unraid host through VirtualBox NAT on a non-default iSCSI port. The primary user is a server administrator, not a storage protocol specialist.

## Workflow

Open the dashboard to see which PC is using each disk, how much space it has allocated, and which storage locations need attention. Create on a mapped path, authorize one client, and use the displayed portal and target on the authorized PC. Keep destructive actions separate from disconnecting. Do not suggest that logical free space is guaranteed physical capacity.

## Stack

The UI framework was delegated. Use React and TypeScript with the Rust API. Keep assets local, use native keyboard controls, and preserve readable status text on narrow screens. See [the specification](docs/spec.md) for runtime constraints.
