import { test } from "node:test";
import assert from "node:assert/strict";
import { JSDOM } from "jsdom";
import { listFrames, evaluateFrame } from "../extension/lib/frames.js";

function setup() {
  const frames = [
    { frameId: 0, parentFrameId: -1, documentId: "doc0", url: "https://jobs.example/apply" },
    { frameId: 3, parentFrameId: 0, documentId: "doc3", url: "https://forms.example/form" },
  ];
  globalThis.chrome = {
    webNavigation: { getAllFrames: async () => frames },
    scripting: { executeScript: async ({ target, func, args, world }) => {
      assert.deepEqual(target.documentIds, ["doc3"]);
      assert.equal(world, "MAIN");
      return [{ result: await func(...args) }];
    } },
  };
  return frames;
}

test("lists cross-origin frames with parent and document identity", async () => {
  setup();
  const frames = await listFrames(7);
  assert.deepEqual(frames[1], { frameId: 3, parentFrameId: 0, documentId: "doc3", url: "https://forms.example/form", origin: "https://forms.example", crossOrigin: true });
  assert.equal(frames[0].crossOrigin, false);
});

test("evaluates JSON in the specified frame and reads open shadow roots", async () => {
  setup();
  const dom = new JSDOM("<div id='host'></div>");
  globalThis.document = dom.window.document;
  document.querySelector("#host").attachShadow({ mode: "open" }).innerHTML = "<input value='hello'>";
  assert.equal(await evaluateFrame(7, { frameId: 3, expression: "({value: document.querySelector('#host').shadowRoot.querySelector('input').value})" }), '{"value":"hello"}');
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

test("frame ops refuse tabs outside the session group before inspecting frames", async () => {
  let queried = false;
  const noop = { addListener() {} };
  globalThis.chrome = {
    storage: { session: { get: async () => ({ "mahcode-groups": { session: { groupId: 5, windowId: 7 } } }) } },
    tabGroups: { get: async () => ({ id: 5 }) },
    tabs: { query: async () => [{ id: 1, groupId: 5 }], onRemoved: noop, onUpdated: noop },
    debugger: { onDetach: noop, onEvent: noop },
    webNavigation: { getAllFrames: async () => { queried = true; return []; } },
  };
  const { TOOLS } = await import("../extension/lib/tools.js");
  for (const op of ["direct_list_frames", "direct_evaluate_frame"]) {
    await assert.rejects(TOOLS[op]({ tabId: 99, frameId: 0, expression: "1" }, { session: "session" }), /not in this session's tab group/);
  }
  assert.equal(queried, false);
});
