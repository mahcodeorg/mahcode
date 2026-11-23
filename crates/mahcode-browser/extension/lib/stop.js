// Pure helpers for the in-page Stop control (no chrome.* APIs, testable
// with node:test).

/** How long after Stop new requests of that session are refused. */
export const STOP_GRACE_MS = 2000;
/** A page Stop arriving this soon after agent input on the tab is ignored. */
export const INPUT_GUARD_MS = 400;

const SESSION_ID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;

/** True for real mahcode session ids (the only ones the host forwards). */
export function isSessionId(session) {
  return typeof session === "string" && SESSION_ID.test(session);
}

/**
 * The session owning tab group `groupId` in the `mahcode-groups` map
 * ({session: {groupId, ...}}), or null.
 */
export function sessionForGroup(groups, groupId) {
  if (!groups || typeof groupId !== "number" || groupId < 0) return null;
  for (const [session, record] of Object.entries(groups)) {
    if (record && record.groupId === groupId) return session;
  }
  return null;
}

/** True while `session` was stopped less than `graceMs` ago. */
export function stoppedRecently(stoppedAt, now, graceMs = STOP_GRACE_MS) {
  return typeof stoppedAt === "number" && now - stoppedAt < graceMs;
}

/**
 * True while agent input (CDP click/key/type) runs on a tab or ended less than
 * INPUT_GUARD_MS ago: `busyUntil` is Infinity during input, then its end time.
 */
export function inputActive(busyUntil, now) {
  return typeof busyUntil === "number" && now < busyUntil + INPUT_GUARD_MS;
}
