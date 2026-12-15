# TgtDock

Connect file-backed disks on Unraid to a Windows or Linux PC over iSCSI. Use the web dashboard to allocate space, authorize one PC per disk and monitor sessions.

**Preview for disposable test data only.** Do not expose iSCSI to the internet. CHAP authenticates clients but does not encrypt traffic.

[Install on Unraid](https://github.com/N0Works/TgtDock#install-on-unraid) · [한국어](https://github.com/N0Works/TgtDock/blob/main/README.ko.md) · [Source and issues](https://github.com/N0Works/TgtDock)

## Choose a tag

- Look for a numbered `linux/amd64` runtime under **Tags**. Set the Unraid template's **Repository** to `ahhgo326/tgtdock:VERSION` with the exact tag. No `latest` tag is published.
- If there are no runtime tags, build `tgtdock:local` from source instead.
- `VERSION-source` contains the corresponding sources, not a runnable server. See [licenses and extraction instructions](https://github.com/N0Works/TgtDock/blob/main/THIRD_PARTY_NOTICES.md).

## Before starting

Use the [Unraid template](https://github.com/N0Works/TgtDock/blob/main/unraid/my-tgtdock.xml) with host networking, all capabilities dropped and no privileged mode. Map private `/config` and dedicated `/disks` directories writable by UID 99. Do not attach host devices or the Docker socket.

Set `WEB_IP` and `ISCSI_IP` to local server addresses. Use a random `SETUP_CODE` of at least 16 characters for initial setup. Open `https://SERVER-IP:8326`, create the administrator, then remove the setup code before connecting a PC. Keep TCP 3260 on a trusted storage network. Disconnect clients before stopping or updating the container.
