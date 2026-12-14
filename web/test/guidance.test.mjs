import assert from "node:assert/strict";
import test from "node:test";
import { canCreate, loginIssue } from "../src/guidance.ts";

test("check UTF-8 byte limits, not JavaScript string lengths", () => {
  assert.equal(loginIssue("가".repeat(4)), undefined);
  assert.equal(loginIssue("a".repeat(11)), "passwordLength");
  assert.equal(loginIssue("b".repeat(128)), undefined);
  assert.equal(loginIssue("가".repeat(43)), "passwordLength");
});

test("check only first-run fields at enrollment", () => {
  const code = "a".repeat(16), password = "b".repeat(12);
  assert.equal(loginIssue(password, { code: "  short  ", repeat: password }), "shortCode");
  assert.equal(loginIssue(code, { code, repeat: code }), "codeReuse");
  assert.equal(loginIssue(password, { code, repeat: code }), "mismatch");
  assert.equal(loginIssue(password, { code, repeat: password }), undefined);
  assert.equal(loginIssue(code), undefined);
});

test("only offer creation on usable storage", () => {
  const location = { sparse: true, read_only: false, free: 64 * 2 ** 20 + 1 };
  assert.ok(canCreate(location));
  for (const change of [{ sparse: false }, { read_only: true }, { free: null }, { free: location.free - 1 }])
    assert.ok(!canCreate({ ...location, ...change }));
});
