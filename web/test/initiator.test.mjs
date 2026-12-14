import assert from "node:assert/strict";
import test from "node:test";
import { linuxCommands, portalAddress, validAddress, validInitiator } from "../src/initiator.ts";

const portal = "192.0.2.5:3262";
const target = `iqn.2026-01.local.tgtdock:${"ab".repeat(16)}`;

test("accept Windows and Linux IQNs and reject pasted config lines and invalid IPs", () => {
  for (const iqn of ["iqn.1991-05.com.microsoft:pc", "iqn.1993-08.org.debian:01:1234", "iqn.2005-03.org.open-iscsi:abcdef"])
    assert.ok(validInitiator(iqn));
  for (const iqn of ["InitiatorName=iqn.1993-08.org.debian:01:ab", "iqn.test:PC01", "iqn.1993-08.example:", "iqn.test:" + "a".repeat(215)])
    assert.ok(!validInitiator(iqn));
  assert.ok(validAddress("192.0.2.3"));
  for (const ip of ["192.0.2.3/24", "0.0.0.0", "239.1.2.3", "255.255.255.255", "100.1.1.256", "010.1.1.1", "host"])
    assert.ok(!validAddress(ip));
});

test("scope Linux commands to the selected node and omit secrets and destructive actions", () => {
  const c = linuxCommands(portal, target, "td12");
  assert.equal(portalAddress(portal), "192.0.2.5");
  assert.ok(c.discover.endsWith("-o new --discover"));
  assert.ok(c.locate.includes(`nodes/${target}/192.0.2.5,3262,1/default`));
  assert.ok(c.chap.endsWith("username = td12"));
  for (const action of ["login", "logout"])
    assert.equal(c[action], `sudo iscsiadm -m node -T ${target} -p ${portal} -I default --${action}`);
  const { autoLogin, ...other } = c;
  assert.equal(autoLogin, `sudo iscsiadm -m node -T ${target} -p ${portal} -I default -o update -n node.startup -v automatic`);
  assert.match(c.check, /FSTYPE,UUID,MOUNTPOINTS/);
  assert.doesNotMatch(Object.values(other).join("\n"), /password|--logoutall|--loginall|mkfs|(?:--op|-o) (?:delete|update)/);
  for (const unsafe of ["; id", "\n", "$(id)", " `id`", "'", "/../x"]) {
    assert.equal(linuxCommands(portal + unsafe, target, "td12"), undefined);
    assert.equal(linuxCommands(portal, target + unsafe, "td12"), undefined);
    assert.equal(linuxCommands(portal, target, "td12" + unsafe), undefined);
  }
  for (const invalid of ["1.2.3.4", "1.2.3.4:0", "1.2.3.4:65536", "1.2.3.4:3260:1"])
    assert.equal(portalAddress(invalid), undefined);
});
