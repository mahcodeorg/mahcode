import { test } from "node:test";
import assert from "node:assert/strict";
import { JSDOM } from "jsdom";
import { resetCdpState } from "../extension/lib/cdp.js";
import { listFrames, evaluateFrame } from "../extension/lib/frames.js";

function setup({ sendCommand } = {}) {
  resetCdpState();
  const noop = { addListener() {}, removeListener() {} };
  let eventListener;
  const frames = [
    { frameId: 0, parentFrameId: -1, documentId: "doc0", url: "https://jobs.example/apply" },
    { frameId: 3, parentFrameId: 0, documentId: "doc3", url: "https://forms.example/form" },
  ];
  globalThis.chrome = {
    webNavigation: { getAllFrames: async () => frames },
    tabs: { onRemoved: noop, onUpdated: noop },
    debugger: {
      attach: async () => {},
      sendCommand: sendCommand || (async () => ({})),
      onDetach: noop,
      onEvent: { addListener(fn) { eventListener = fn; } },
    },
    scripting: {
      executeScript: async ({ target, func, args, world }) => {
        assert.deepEqual(target.documentIds, ["doc3"]);
        assert.equal(world, "MAIN");
        return [{ result: await func(...args) }];
      },
    },
  };
  chrome.debugger.emit = (...args) => eventListener(...args);
  return frames;
}

test("lists cross-origin frames with parent and document identity", async () => {
  setup();
  const frames = await listFrames(7);
  assert.deepEqual(frames[1], {
    frameId: 3,
    parentFrameId: 0,
    url: "https://forms.example/form",
    origin: "https://forms.example",
    documentId: "doc3",
    crossOrigin: true,
  });
  assert.equal(frames[0].crossOrigin, false);
});

test("evaluates JSON in the specified frame and reads open shadow roots", async () => {
  setup();
  const dom = new JSDOM("<div id='host'></div>");
  globalThis.document = dom.window.document;
  document.querySelector("#host").attachShadow({ mode: "open" }).innerHTML = "<input value='hello'>";
  assert.equal(
    await evaluateFrame(7, {
      frameId: 3,
      expression: "({value: document.querySelector('#host').shadowRoot.querySelector('input').value})",
    }),
    '{"value":"hello"}',
  );
  delete globalThis.document;
});

test("reports missing, detached, evaluation and size errors", async () => {
  const frames = setup();
  await assert.rejects(evaluateFrame(7, { frameId: 9, expression: "1" }), { directCode: "frame_not_found" });
  await assert.rejects(evaluateFrame(7, { frameId: 3, expectedDocumentId: "old", expression: "1" }), { directCode: "frame_detached" });
  await assert.rejects(evaluateFrame(7, { frameId: 3, expression: "throw new Error('bad')" }), { directCode: "eval_error", message: "bad" });
  await assert.rejects(evaluateFrame(7, { frameId: 3, expression: "'x'.repeat(300000)" }), { directCode: "result_too_large" });
  chrome.scripting.executeScript = async () => { frames.pop(); throw Error("detached"); };
  await assert.rejects(evaluateFrame(7, { frameId: 3, expression: "1" }), { directCode: "frame_detached" });
});

test("CSP EvalError triggers CDP fallback for same-origin subframe via createIsolatedWorld", async () => {
  const cdpCalls = [];
  setup({
    sendCommand: async (target, method, params) => {
      cdpCalls.push({ target, method, params });
      if (method === "Page.getFrameTree") {
        return {
          frameTree: {
            frame: { id: "F0", url: "https://jobs.example/apply" },
            childFrames: [{ frame: { id: "F3", parentId: "F0", url: "https://forms.example/form" } }],
          },
        };
      }
      if (method === "Target.getTargets") return { targetInfos: [] };
      if (method === "Page.createIsolatedWorld") {
        assert.equal(params.frameId, "F3");
        return { executionContextId: 77 };
      }
      if (method === "Runtime.evaluate") {
        assert.equal(target.sessionId, undefined);
        assert.equal(params.contextId, 77);
        assert.equal(params.returnByValue, true);
        assert.equal(params.awaitPromise, true);
        return { result: { type: "object", value: { ok: true, count: 3 } } };
      }
      return {};
    },
  });
  chrome.scripting.executeScript = async () => [
    { result: { cspBlocked: true, error: "EvalError: Refused to evaluate a string as JavaScript because 'unsafe-eval' is not allowed" } },
  ];

  const out = await evaluateFrame(7, { frameId: 3, expression: "({ ok: true, count: 3 })" });
  assert.equal(out, '{"ok":true,"count":3}');
  assert.ok(cdpCalls.some((c) => c.method === "Page.createIsolatedWorld"));
  assert.ok(cdpCalls.some((c) => c.method === "Runtime.evaluate" && c.params.contextId === 77));
});

test("CSP EvalError triggers CDP fallback for cross-origin OOPIF via flattened session", async () => {
  const cdpCalls = [];
  setup({
    sendCommand: async (target, method, params) => {
      cdpCalls.push({ target, method, params });
      if (method === "Target.setAutoAttach") {
        chrome.debugger.emit({ tabId: 7 }, "Target.attachedToTarget", { sessionId: "SID-3", targetInfo: { type: "iframe", targetId: "T3", url: "https://forms.example/form" } });
      }
      if (method === "Page.getFrameTree") return { frameTree: { frame: target.sessionId ? { id: "F3", url: "https://forms.example/form" } : { id: "F0", url: "https://jobs.example/apply" } } };
      if (method === "Page.createIsolatedWorld") return { executionContextId: 77 };
      if (method === "Runtime.evaluate") {
        assert.deepEqual(target, { tabId: 7, sessionId: "SID-3" });
        assert.equal(params.returnByValue, true);
        assert.equal(params.awaitPromise, true);
        return { result: { type: "string", value: "from-oopif" } };
      }
      return {};
    },
  });
  chrome.scripting.executeScript = async () => {
    throw new EvalError("Refused to evaluate a string as JavaScript (CSP)");
  };

  const out = await evaluateFrame(7, { frameId: 3, expression: "document.title" });
  assert.equal(out, '"from-oopif"');
  assert.ok(cdpCalls.some((c) => c.method === "Target.setAutoAttach"));
  assert.ok(cdpCalls.some((c) => c.method === "Runtime.enable" && c.target.sessionId === "SID-3"));
  assert.ok(!cdpCalls.some((c) => c.method === "Target.detachFromTarget"));
});

test("CSP CDP fallback enforces 256 KiB cap and structured eval_error", async () => {
  let mode = "too_large";
  setup({
    sendCommand: async (_target, method) => {
      if (method === "Page.getFrameTree") {
        return { frameTree: { frame: { id: "F0", url: "https://jobs.example/apply" } } };
      }
      if (method === "Runtime.evaluate") {
        if (mode === "too_large") return { result: { type: "string", value: "a".repeat(300_000) } };
        return { exceptionDetails: { text: "Uncaught", exception: { description: "ReferenceError: nope" } } };
      }
      return {};
    },
  });
  chrome.scripting.executeScript = async () => [{ result: { cspBlocked: true, error: "EvalError" } }];
  await assert.rejects(evaluateFrame(7, { frameId: 0, expression: "'a'.repeat(300000)" }), { directCode: "result_too_large" });
  mode = "exception";
  await assert.rejects(evaluateFrame(7, { frameId: 0, expression: "nope" }), { directCode: "eval_error", message: "ReferenceError: nope" });
});

test("frame ops refuse tabs outside the session group before inspecting frames", async () => {
  let queried = false;
  const noop = { addListener() {}, removeListener() {} };
  let eventListener;
  globalThis.chrome = {
    storage: { session: { get: async () => ({ "mahcode-groups": { session: { groupId: 5, windowId: 7 } } }) } },
    tabGroups: { get: async () => ({ id: 5 }) },
    tabs: { query: async () => [{ id: 1, groupId: 5 }], onRemoved: noop, onUpdated: noop },
    debugger: { onDetach: noop, onEvent: noop },
    webNavigation: { getAllFrames: async () => { queried = true; return []; } },
  };
  const { TOOLS } = await import("../extension/lib/tools.js");
  for (const op of [
    "direct_list_frames",
    "direct_evaluate_frame",
    "direct_frame_click",
    "direct_frame_type",
    "direct_frame_set_value",
    "direct_frame_upload",
    "direct_wait_navigation",
    "direct_wait_network_idle",
    "direct_wait_selector",
  ]) {
    await assert.rejects(
      TOOLS[op]({ tabId: 99, frameId: 0, expression: "1", selector: "#x", value: "v", paths: ["/a"] }, { session: "session" }),
      /not in this session's tab group/,
    );
  }
  assert.equal(queried, false);
});

test("missing auto-attached target reports the routing cause", async () => {
  setup({ sendCommand: async (_target, method) => method === "Page.getFrameTree"
    ? { frameTree: { frame: { id: "F0", url: "https://jobs.example/apply" } } } : {} });
  chrome.scripting.executeScript = async () => [{ result: { cspBlocked: true } }];
  await assert.rejects(evaluateFrame(7, { frameId: 3, expression: "1" }),
    { directCode: "frame_detached", message: /no matching child target/ });
});
