import { test } from "node:test";
import assert from "node:assert/strict";
import { INPUT_GUARD_MS, STOP_GRACE_MS, inputActive, isSessionId, sessionForGroup, stoppedRecently } from "../extension/lib/stop.js";

const SID = "0f180cd6-f36f-415d-b1b8-773cd1d10550";

test("isSessionId accepts only uuid-shaped strings", () => {
  assert.ok(isSessionId(SID));
  assert.ok(isSessionId(SID.toUpperCase()));
  for (const bad of ["default", "doctor", "", `${SID}x`, ` ${SID}`, SID.slice(1), SID.replaceAll("-", ""), null, undefined, 42, {}]) {
    assert.equal(isSessionId(bad), false, String(bad));
  }
});

test("sessionForGroup finds the owner, rejects bad ids", () => {
  const groups = { a: { groupId: 3 }, b: { groupId: 7, windowId: 1 }, c: null };
  assert.equal(sessionForGroup(groups, 7), "b");
  assert.equal(sessionForGroup(groups, 3), "a");
  assert.equal(sessionForGroup(groups, 0), null);
  assert.equal(sessionForGroup(groups, -1), null);
  assert.equal(sessionForGroup(groups, "7"), null);
  assert.equal(sessionForGroup(null, 7), null);
  assert.equal(sessionForGroup({ z: { groupId: 0 } }, 0), "z");
});

test("stoppedRecently: strict grace window", () => {
  assert.equal(STOP_GRACE_MS, 2000);
  assert.ok(stoppedRecently(1000, 1000));
  assert.ok(stoppedRecently(1000, 2999));
  assert.equal(stoppedRecently(1000, 3000), false);
  assert.ok(stoppedRecently(1000, 1099, 100));
  assert.equal(stoppedRecently(1000, 1100, 100), false);
  assert.equal(stoppedRecently(undefined, 1000), false);
  assert.equal(stoppedRecently("1000", 1000), false);
});

test("inputActive: during input and INPUT_GUARD_MS after", () => {
  assert.equal(INPUT_GUARD_MS, 400);
  assert.ok(inputActive(Infinity, Date.now()));
  assert.ok(inputActive(1000, 500));
  assert.ok(inputActive(1000, 1399));
  assert.equal(inputActive(1000, 1400), false);
  assert.equal(inputActive(undefined, 0), false);
  assert.equal(inputActive(null, 0), false);
});
