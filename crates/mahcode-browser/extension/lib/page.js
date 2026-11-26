// Calls into the page agent (content/agent.js) of a tab's main frame.

export async function pageCall(tabId, fn, args = {}) {
  let results;
  try {
    await chrome.scripting.executeScript({ target: { tabId }, files: ["lib/mask.js", "content/agent.js"] });
    results = await chrome.scripting.executeScript({
      target: { tabId },
      func: (name, input) => {
        try {
          return { ok: globalThis.__mahcode[name](input) };
        } catch (error) {
          return { error: error && error.message ? error.message : String(error) };
        }
      },
      args: [fn, args],
    });
  } catch (error) {
    throw new Error(`Cannot read this page (${error.message || error}). Browser pages such as chrome:// and the Web Store cannot be automated.`);
  }
  const outcome = results && results[0] && results[0].result;
  if (!outcome) throw new Error("The page did not answer (it may be navigating). Try again.");
  if (outcome.error) throw new Error(outcome.error);
  return outcome.ok;
}

/** Best effort: the "controlled by mahcode" badge. */
export async function markControlled(tabId) {
  try {
    await pageCall(tabId, "showControlled");
  } catch {}
}

/** Best effort: switch the tab's overlay to "stopped". */
export async function markStopped(tabId) {
  try {
    await pageCall(tabId, "showStopped");
  } catch {}
}

/** Refuse agent pointer actions on mahcode's own Stop control. */
export async function assertNotOverlay(tabId, [x, y]) {
  let hit = false;
  try {
    hit = await pageCall(tabId, "overlayHit", { x, y });
  } catch {}
  if (hit) throw new Error("That point is mahcode's Stop control; agents cannot click it. Pick another target.");
}

/** Test a point against the Stop overlay without altering agent guard behavior. */
export async function overlayHit(tabId, [x, y]) {
  return pageCall(tabId, "overlayHit", { x, y });
}
