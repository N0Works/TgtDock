# Security policy

TgtDock is a source preview. Security fixes target the current `main` branch. There are no supported stable releases yet.

## Report privately

Do not put sensitive details in public issues, discussions or pull requests. On the project’s GitHub repository, open **Security → Advisories → Report a vulnerability** if available. If private reporting is unavailable, ask for a private contact channel in an issue without describing the problem. Wait for a private channel before sharing details.

Include the affected revision, relevant software versions, expected behavior, impact and the smallest safe reproduction using disposable data. Do not attach a real database, disk image, configuration directory, Docker template export, TLS private key, session cookie, setup code, password or CHAP secret. Replace addresses, IQNs, machine names and personal paths with examples. If a secret was exposed, revoke or rotate it; editing a post or deleting a file is not enough.

## Deployment boundary

- Keep management and iSCSI endpoints on trusted private networks. Do not expose them to the Internet. HTTPS protects the dashboard; CHAP does **not** encrypt iSCSI traffic.
- Verify the certificate fingerprint independently. Use separate enrollment, administrator and disk secrets. Remove the first-run code after enrollment and before attaching clients.
- Protect both configuration and disk directories, including backups. Configuration contains recoverable CHAP secrets. Never grant the container privileged mode or the Docker socket.
- Use disposable disks. Stop writes and disconnect clients before changing storage mappings or replacing a container. See [safe operation](README.md#operate-safely).
