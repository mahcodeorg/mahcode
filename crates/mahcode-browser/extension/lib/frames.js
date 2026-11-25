// Direct-client frame operations. Chrome frame IDs are scoped to a tab.
const MAX_RESULT_BYTES = 256 * 1024;

function fail(code, message) {
  return Object.assign(new Error(message), { directCode: code });
}

async function inventory(tabId) {
  return (await chrome.webNavigation.getAllFrames({ tabId })) || [];
}

function origin(url) {
  try { return new URL(url).origin; } catch { return "null"; }
}

export async function listFrames(tabId) {
  const frames = await inventory(tabId);
  const main = frames.find((frame) => frame.frameId === 0);
  const topOrigin = origin(main?.url || "");
  return frames.map((frame) => ({
    frameId: frame.frameId, parentFrameId: frame.parentFrameId,
    url: frame.url, documentId: frame.documentId, origin: origin(frame.url),
    crossOrigin: origin(frame.url) !== topOrigin,
  }));
}

export async function evaluateFrame(tabId, args) {
  const frames = await inventory(tabId);
  const frame = frames.find((item) => item.frameId === args.frameId);
  if (!frame) {
    throw fail("frame_not_found", `Frame ${args.frameId} was not found in tab ${tabId}.`);
  }
  if (!frame.documentId || (args.expectedDocumentId && args.expectedDocumentId !== frame.documentId)) {
    throw fail("frame_detached", `Frame ${args.frameId} changed before evaluation.`);
  }
  if (typeof args.expression !== "string" || !args.expression.trim()) {
    throw fail("eval_error", "A non-empty expression is required.");
  }
  let result;
  try {
    const results = await chrome.scripting.executeScript({
      target: { tabId, documentIds: [frame.documentId] }, world: "MAIN",
      func: async (expression) => {
        try {
          const value = await (0, eval)(expression);
          const encoded = JSON.stringify(value);
          if (encoded === undefined) return { error: "Result is not JSON-serialisable." };
          if (new TextEncoder().encode(encoded).length > 256 * 1024) return { tooLarge: true };
          return { encoded };
        } catch (error) { return { error: String(error?.message || error) }; }
      },
      args: [args.expression],
    });
    result = results[0]?.result;
  } catch (error) {
    let alive = false;
    try { alive = (await inventory(tabId)).some((frame) => frame.frameId === args.frameId); } catch {}
    if (!alive) throw fail("frame_detached", `Frame ${args.frameId} detached during evaluation.`);
    throw fail("eval_error", String(error?.message || error));
  }
  if (result?.tooLarge) throw fail("result_too_large", `Result exceeds ${MAX_RESULT_BYTES} bytes.`);
  if (!result || result.error) throw fail("eval_error", result?.error || "Frame returned no result.");
  if (new TextEncoder().encode(result.encoded).length > MAX_RESULT_BYTES) {
    throw fail("result_too_large", `Result exceeds ${MAX_RESULT_BYTES} bytes.`);
  }
  return result.encoded;
}
