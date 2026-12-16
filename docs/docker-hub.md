# TgtDock

Connect file-backed disks on a Linux Docker host to a Windows PC over iSCSI. Debian and Ubuntu clients are in preview. Use the web dashboard to allocate space, authorize one PC per disk and monitor sessions.

**Preview for disposable test data only.** Do not expose iSCSI to the internet. CHAP authenticates clients but does not encrypt traffic.

[Docker Run and Compose](https://github.com/N0Works/TgtDock#install-with-docker) · [한국어](https://github.com/N0Works/TgtDock/blob/main/README.ko.md) · [Source and issues](https://github.com/N0Works/TgtDock)

## Choose a tag

- Look for a numbered `linux/amd64` runtime under **Tags**. Set `TGTDOCK_IMAGE` to `ahhgo326/tgtdock:VERSION` with the exact tag. No `latest` tag is published.
- If there are no runtime tags, build `tgtdock:local` from source instead.
- `VERSION-source` contains the corresponding sources, not a runnable server. See [licenses and extraction instructions](https://github.com/N0Works/TgtDock/blob/main/THIRD_PARTY_NOTICES.md).

## Before starting

Use host networking, drop all capabilities and disable privilege escalation as shown in [compose.yaml](https://github.com/N0Works/TgtDock/blob/main/compose.yaml). Bind separate persistent directories to `/config` and `/disks`, writable by UID 99 / GID 100. Do not attach host devices or the Docker socket.

Set `WEB_IP` and `ISCSI_IP` to local server addresses. Use a random `SETUP_CODE` of at least 16 characters for initial setup. Open `https://SERVER-IP:8326`. Verify the browser certificate’s SHA-256 fingerprint against trusted container logs before entering credentials. Create the administrator, then recreate the container without the setup code before connecting a PC. Keep TCP 3260 on a trusted storage network. Disconnect clients before stopping or updating the container.
