export function validAddress(ip: string) {
  const octets = ip.split(".");
  return octets.length === 4 && octets.every((n) => /^(0|[1-9]\d{0,2})$/.test(n) && Number(n) < 256)
    && ip !== "0.0.0.0" && ip !== "255.255.255.255" && !(+octets[0] >= 224 && +octets[0] <= 239);
}

export function validInitiator(iqn: string) {
  return iqn.length >= 12 && iqn.length <= 223 && /^iqn\.[a-z0-9.-]+:[a-z0-9.:-]+$/.test(iqn);
}

export function portalAddress(portal: string) {
  const [address, port, extra] = portal.split(":");
  if (extra === undefined && validAddress(address) && /^[1-9]\d{0,4}$/.test(port) && +port <= 65535)
    return address;
}

// Only server-generated identifiers can become shell text. No client input or CHAP secret.
export function linuxCommands(portal: string, target: string, user: string) {
  const address = portalAddress(portal);
  if (!address || !/^iqn\.2026-01\.local\.tgtdock:[a-f0-9]{32}$/.test(target) || !/^td[1-9]\d*$/.test(user))
    return;
  const node = `sudo iscsiadm -m node -T ${target} -p ${portal} -I default`;
  const record = `nodes/${target}/${address},${portal.split(":")[1]},1/default`;
  return {
    discover: `sudo iscsiadm -m discoverydb -t sendtargets -p ${portal} -I default -o new --discover`,
    locate: `for root in /etc/iscsi /var/lib/iscsi; do\n  file="$root/${record}"\n  if sudo test -f "$file"; then echo "$file"; fi\ndone`,
    chap: `node.session.auth.authmethod = CHAP\nnode.session.auth.username = ${user}`,
    login: `${node} --login`,
    autoLogin: `${node} -o update -n node.startup -v automatic`,
    logout: `${node} --logout`,
    check: "sudo iscsiadm -m session -P 3\nlsblk -o NAME,SIZE,SERIAL,FSTYPE,UUID,MOUNTPOINTS",
  };
}
