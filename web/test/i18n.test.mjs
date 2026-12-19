import assert from "node:assert/strict";
import test from "node:test";
import { readdirSync } from "node:fs";
import { en } from "../src/locales/en.ts";
import { ko } from "../src/locales/ko.ts";
import { koreanError } from "../src/locales/errors.ts";

test("preserve identifiers and confirmation text in both languages", () => {
  for (const t of [en, ko]) {
    const file = "backup.$&.raw";
    assert.ok(t.confirmImage(file).includes(file));
    assert.ok(t.confirmDisk("Test-01").includes("Test-01"));
    for (const done of Object.values(t.done)) assert.ok(done(file).includes(file));
    assert.ok(t.capacity("1 GiB", "2 TiB").includes("2 TiB"));
  }
  assert.equal(en.groups("1"), "1 duplicate group found.");
  assert.equal(en.groups("2"), "2 duplicate groups found.");
  assert.equal(ko.counts("1,024", "3"), "미등록 1,024개 · 격리 3개");
});

test("TCP selection identifies the default and unavailable overrides", () => {
  for (const t of [en, ko]) {
    assert.ok(t.tcpDefault(t.tcpHost).includes(t.tcpHost));
    assert.match(t.tcpUnavailable("BBR", "Reno"), /BBR.*Reno/);
  }
  assert.match(koreanError("TCP congestion control unavailable"), /TCP 혼잡 제어/);
});

test("split disk placement and limits are localized", () => {
  for (const t of [en, ko]) {
    assert.match(t.partSummary(125, 4), /125.*4 GiB/);
    assert.match(t.selectedFree("600 GiB"), /600 GiB/);
    assert.notEqual(t.singleImage, t.splitImage);
    assert.match(t.liveGrow, /Windows/);
    assert.notEqual(t.liveGrow, t.expandHint);
  }
  assert.match(en.linux.liveGrow, /not verified.*unmount.*log out.*unpublish.*offline/i);
  assert.match(ko.linux.liveGrow, /검증하지 않.*마운트 해제.*연결을 끊.*게시를 해제.*오프라인/);
  assert.match(koreanError("Cannot open disk part"), /조각/);
  assert.match(koreanError("Published capacity differs from saved size"), /용량/);
});

test("maintenance labels distinguish matches from physical savings", () => {
  for (const { optimization: t } of [en, ko]) {
    assert.match(t.daily("19:00", "UTC"), /19:00 · UTC/);
    assert.match(t.idleAfter(10), /10/);
    assert.notEqual(t.idle, t.enable);
    assert.match(t.bytes("10 GiB", "2 GiB"), /10 GiB.*2 GiB/);
    assert.match(t.states.preempted, /PC/);
    assert.notEqual(t.states.preempted, t.states.cancelled);
    assert.match(t.incremental("3"), /3/);
    assert.match(t.cacheFailed, /\/config/);
    assert.ok(t.noData);
  }
  assert.equal(ko.optimization.daily("04:00", ko.optimization.seoul), "매일 04:00 · 서울");
  assert.match(en.optimization.daily("23:59", "Europe/London"), /23:59 · Europe\/London/);
  assert.match(koreanError("Invalid time zone"), /시간대/);
  assert.equal(ko.optimization.minutes(10), "10분");
  assert.equal(en.optimization.minutes(1), "1 minute");
  assert.match(koreanError("Invalid idle interval"), /유휴 시간/);
});

test("guide Windows users in their chosen language without screenshots", () => {
  for (const { windows } of [en, ko]) {
    assert.match(windows.name, /IQN/);
    assert.match(windows.secret, /CHAP.*12[–~]16/);
    assert.ok(windows.reconnect.includes(windows.verify));
  }
  assert.match(en.windows.open, /iSCSI Initiator/);
  assert.match(ko.windows.open, /iSCSI 초기자/);
  assert.match(en.windows.startService, /Microsoft iSCSI.*Yes/);
  assert.match(ko.windows.startService, /Microsoft iSCSI.*예/);
  assert.match(en.windows.portal, /Discover Portal/);
  assert.match(ko.windows.portal, /포털 검색/);
});

test("match localized Linux examples to the bundled images", () => {
  const files = readdirSync(new URL("../public/guide/", import.meta.url)).sort();
  assert.deepEqual(files, ["linux-iqn.png", "linux-uuid.png"]);
  for (const { guide } of [en, ko]) {
    assert.deepEqual(Object.keys(guide).map(name => `${name}.png`).sort(), files);
    for (const image of Object.values(guide)) assert.ok(image.title && image.hint);
  }
});

test("Docker setup and client address hints do not assume a host platform", () => {
  for (const t of [en, ko]) {
    for (const hint of [t.setupHelp, t.resetCode, t.shortCode, t.clearCodeHint, t.clearLater, t.ipHint]) {
      assert.doesNotMatch(hint, /Unraid/i);
    }
    assert.match(t.setupHelp, /SETUP_CODE/);
    assert.match(t.resetCode, /16/);
    assert.match(t.clearCodeHint, /SETUP_CODE/);
    assert.match(t.clearLater, /PC/);
  }
  assert.match(en.clearCodeHint, /recreate/i);
  assert.match(ko.clearCodeHint, /다시 만/);
});

test("Windows setup explains how to find the client address without a shell", () => {
  assert.match(en.ipHint, /Settings → Network & internet/);
  assert.match(ko.ipHint, /설정 → 네트워크 및 인터넷/);
  for (const { ipHint } of [en, ko]) {
    assert.match(ipHint, /IPv4/);
    assert.match(ipHint, /NAT/);
    assert.doesNotMatch(ipHint, /ipconfig/i);
  }
});

test("translate API messages without exposing arbitrary diagnostic text", () => {
  assert.match(koreanError("Invalid administrator credentials"), /비밀번호/);
  assert.match(koreanError("Type the quarantined filename to delete it"), /이름/);
  assert.match(koreanError("Cannot move image without overwriting: OS error"), /덮어쓰기/);
  assert.equal(koreanError("constructor"), undefined);
  assert.equal(koreanError("Unknown internal error"), undefined);
});
