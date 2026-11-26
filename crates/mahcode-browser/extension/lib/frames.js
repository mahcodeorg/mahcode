
// Direct-client frame inspection, CDP target routing, and CSP-fallback evaluation.
// Chrome frame IDs are scoped to a tab.

import { attach, cdp, executionContextFor, sendSession, childSessionsFor } from "./cdp.js";

export const MAX_RESULT_BYTES = 256 * 1024;

export function fail(code, message) {
  return Object.assign(new Error(message), { directCode: code });
}

export async function inventory(tabId) {
  return (await chrome.webNavigation.getAllFrames({ tabId })) || [];
}

function originOf(url) {
  try { return new URL(url).origin; } catch { return "null"; }
}

export async function listFrames(tabId) {
  const frames = await inventory(tabId);
  const main = frames.find((frame) => frame.frameId === 0);
  const topOrigin = originOf(main?.url || "");
  return frames.map((frame) => ({
    frameId: frame.frameId,
    parentFrameId: frame.parentFrameId,
    url: frame.url,
    documentId: frame.documentId,
    origin: originOf(frame.url),
    crossOrigin: originOf(frame.url) !== topOrigin,
  }));
}

/** Verify `frameId` (and optional `expectedDocumentId`) exists in `tabId`. */
export async function resolveFrame(tabId, frameId, expectedDocumentId) {
  const frames = await inventory(tabId);
  const frame = frames.find((item) => item.frameId === frameId);
  if (!frame) {
    throw fail("frame_not_found", `Frame ${frameId} was not found in tab ${tabId}.`);
  }
  if (!frame.documentId || (expectedDocumentId && expectedDocumentId !== frame.documentId)) {
    throw fail("frame_detached", `Frame ${frameId} changed before evaluation.`);
  }
  return { frame, frames };
}

function flattenFrameTree(node, out = []) {
  if (!node || !node.frame) return out;
  out.push(node.frame);
  for (const child of node.childFrames || []) flattenFrameTree(child, out);
  return out;
}

/**
 * Resolve a webNavigation frame to a CDP execution target:
 * - main frame: `{ sessionId: null, cdpFrameId, contextId }`
 * - same-origin subframe: `{ sessionId: null, cdpFrameId, contextId }` (using existing default context or Page.createIsolatedWorld)
 * - cross-origin OOPIF: `{ sessionId, cdpFrameId, contextId: null, detach }` via auto-attached Target.attachedToTarget
 */
export async function withFrameCdpTarget(tabId, frame, fn) {
  await attach(tabId);
  let mainFrames;
  try {
    const { frameTree } = await cdp(tabId, "Page.getFrameTree");
    mainFrames = flattenFrameTree(frameTree);
  } catch (error) {
    throw fail("frame_detached", `Cannot inspect CDP frame tree: ${error?.message || error}`);
  }
  if (frame.frameId === 0) {
    const id = mainFrames[0]?.id;
    if (!id) throw fail("frame_detached", "Main CDP frame is unavailable.");
    return fn({ sessionId: null, cdpFrameId: id, contextId: executionContextFor(tabId, id) });
  }
  const candidates = [];
  const errors = [];
  for (const child of childSessionsFor(tabId)) {
    const error = await child.ready;
    if (error) { errors.push(`Runtime.enable: ${error}`); continue; }
    try {
      const { frameTree } = await sendSession(tabId, child.sessionId, "Page.getFrameTree");
      for (const cdpFrame of flattenFrameTree(frameTree)) {
        if (cdpFrame.url === frame.url) candidates.push({ sessionId: child.sessionId, cdpFrame });
      }
    } catch (error) { errors.push(String(error?.message || error)); }
  }
  if (!candidates.length) {
    for (const cdpFrame of mainFrames.slice(1)) {
      if (cdpFrame.url === frame.url) candidates.push({ sessionId: null, cdpFrame });
    }
  }
  if (candidates.length !== 1) {
    throw fail("frame_detached", `Frame ${frame.frameId}: ${candidates.length ? "ambiguous CDP frame URL" : "no matching child target or main frame"}${errors.length ? `; CDP: ${errors.join("; ")}` : ""}.`);
  }
  const { sessionId, cdpFrame } = candidates[0];
  let contextId = executionContextFor(tabId, cdpFrame.id, sessionId);
  if (contextId === null) {
    try {
      const world = await sendSession(tabId, sessionId, "Page.createIsolatedWorld", {
        frameId: cdpFrame.id, worldName: "mahcode-direct-eval", grantUniveralAccess: false,
      });
      contextId = world.executionContextId;
    } catch (error) {
      throw fail("frame_detached", `Frame ${frame.frameId} CDP context: ${error?.message || error}`);
    }
  }
  return fn({ sessionId, cdpFrameId: cdpFrame.id, contextId });
}


function isCspEvalFailure(error) {
  if (!error) return false;
  const name = String(error.name || "");
  const message = String(error.message || error);
  return name === "EvalError" || /unsafe-eval|Content Security Policy|Refused to evaluate/i.test(message);
}

function encodeBoundedJson(value) {
  const encoded = JSON.stringify(value);
  if (encoded === undefined) throw fail("eval_error", "Result is not JSON-serialisable.");
  if (new TextEncoder().encode(encoded).length > MAX_RESULT_BYTES) {
    throw fail("result_too_large", `Result exceeds ${MAX_RESULT_BYTES} bytes.`);
  }
  return encoded;
}

async function evaluateFrameViaCdp(tabId, frame, expression) {
  try {
    return await withFrameCdpTarget(tabId, frame, async ({ sessionId, contextId }) => {
      const params = {
        expression,
        replMode: true,
        awaitPromise: true,
        returnByValue: true,
        userGesture: true,
      };
      if (contextId !== null && contextId !== undefined) params.contextId = contextId;
      const res = await sendSession(tabId, sessionId, "Runtime.evaluate", params);
      if (res.exceptionDetails) {
        const d = res.exceptionDetails;
        throw fail("eval_error", (d.exception && d.exception.description) || d.text || "Frame evaluation failed.");
      }
      const remote = res.result;
      if (!remote || remote.type === "undefined" || !("value" in remote)) {
        throw fail("eval_error", "Result is not JSON-serialisable.");
      }
      return encodeBoundedJson(remote.value);
    });
  } catch (error) {
    if (error?.directCode) throw error;
    let alive = false;
    try {
      alive = (await inventory(tabId)).some((f) => f.frameId === frame.frameId && f.documentId === frame.documentId);
    } catch {}
    if (!alive) throw fail("frame_detached", `Frame ${frame.frameId} detached during evaluation.`);
    throw fail("eval_error", String(error?.message || error));
  }
}

export async function evaluateFrame(tabId, args) {
  const { frame } = await resolveFrame(tabId, args.frameId, args.expectedDocumentId);
  if (typeof args.expression !== "string" || !args.expression.trim()) {
    throw fail("eval_error", "A non-empty expression is required.");
  }
  let result;
  let needsCdpFallback = false;
  try {
    const results = await chrome.scripting.executeScript({
      target: { tabId, documentIds: [frame.documentId] },
      world: "MAIN",
      func: async (expression) => {
        try {
          const value = await (0, eval)(expression);
          const encoded = JSON.stringify(value);
          if (encoded === undefined) return { error: "Result is not JSON-serialisable." };
          if (new TextEncoder().encode(encoded).length > 256 * 1024) return { tooLarge: true };
          return { encoded };
        } catch (error) {
          const name = String(error?.name || "");
          const message = String(error?.message || error);
          const cspBlocked = name === "EvalError" || /unsafe-eval|Content Security Policy|Refused to evaluate/i.test(message);
          return { error: message, cspBlocked };
        }
      },
      args: [args.expression],
    });
    result = results[0]?.result;
    if (result?.cspBlocked) needsCdpFallback = true;
  } catch (error) {
    if (isCspEvalFailure(error)) {
      needsCdpFallback = true;
    } else {
      let alive = false;
      try { alive = (await inventory(tabId)).some((f) => f.frameId === args.frameId); } catch {}
      if (!alive) throw fail("frame_detached", `Frame ${args.frameId} detached during evaluation.`);
      throw fail("eval_error", String(error?.message || error));
    }
  }
  if (needsCdpFallback) {
    return evaluateFrameViaCdp(tabId, frame, args.expression);
  }
  if (result?.tooLarge) throw fail("result_too_large", `Result exceeds ${MAX_RESULT_BYTES} bytes.`);
  if (!result || result.error) throw fail("eval_error", result?.error || "Frame returned no result.");
  if (new TextEncoder().encode(result.encoded).length > MAX_RESULT_BYTES) {
    throw fail("result_too_large", `Result exceeds ${MAX_RESULT_BYTES} bytes.`);
  }
  return result.encoded;
}
