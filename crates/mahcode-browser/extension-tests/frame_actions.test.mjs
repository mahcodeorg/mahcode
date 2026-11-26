import { test } from "node:test";
import assert from "node:assert/strict";
import { JSDOM } from "jsdom";
import { resetCdpState } from "../extension/lib/cdp.js";
import {
  frameClick,
  frameSetValue,
  frameType,
  frameUpload,
  waitNavigation,
  waitNetworkIdle,
  waitSelector,
} from "../extension/lib/frame_actions.js";

function makeEvent() {
  const listeners = new Set();
  return {
    addListener: (fn) => listeners.add(fn),
    removeListener: (fn) => listeners.delete(fn),
    emit: (...args) => { for (const fn of [...listeners]) fn(...args); },
  };
}

function setupEnv({ frames, executeScript, sendCommand, attach, tab } = {}) {
  resetCdpState();
  const onDebuggerEvent = makeEvent();
  const onDebuggerDetach = makeEvent();
  const onTabUpdated = makeEvent();
  const onNavCompleted = makeEvent();
  const noop = { addListener() {}, removeListener() {} };
  const cdpCalls = [];
  let attachCalls = 0;
  const defaultFrames = frames || [
    { frameId: 0, parentFrameId: -1, documentId: "doc0", url: "https://jobs.example/apply" },
    { frameId: 3, parentFrameId: 0, documentId: "doc3", url: "https://ats.example/embed" },
  ];
  const tabState = tab || { id: 7, status: "complete", url: "https://jobs.example/apply", title: "Apply" };

  globalThis.chrome = {
    webNavigation: {
      getAllFrames: async () => defaultFrames,
      onCompleted: onNavCompleted,
    },
    tabs: {
      get: async () => ({ ...tabState }),
      onRemoved: noop,
      onUpdated: onTabUpdated,
    },
    debugger: {
      attach: async (target, version) => {
        attachCalls += 1;
        if (attach) return attach(target, version, attachCalls);
      },
      sendCommand: async (target, method, params) => {
        cdpCalls.push({ target, method, params });
        if (sendCommand) return sendCommand(target, method, params);
        return {};
      },
      onDetach: onDebuggerDetach,
      onEvent: onDebuggerEvent,
    },
    scripting: {
      executeScript: executeScript || (async () => [{ result: { ok: false } }]),
    },
  };
  return {
    cdpCalls,
    getAttachCalls: () => attachCalls,
    onDebuggerEvent,
    onDebuggerDetach,
    onTabUpdated,
    onNavCompleted,
    tabState,
    frames: defaultFrames,
  };
}

test("frameClick translates shadow-DOM element coords from iframe to tab viewport and dispatches CDP mouse events", async () => {
  const parentDom = new JSDOM(`<iframe src="https://ats.example/embed"></iframe>`);
  const iframeEl = parentDom.window.document.querySelector("iframe");
  let iframeScrolled = false;
  iframeEl.scrollIntoView = () => { iframeScrolled = true; };
  iframeEl.getBoundingClientRect = () => ({ left: 100, top: 200, width: 500, height: 400 });
  parentDom.window.getComputedStyle = () => ({ borderLeftWidth: "2px", paddingLeft: "4px", borderTopWidth: "3px", paddingTop: "5px" });

  const childDom = new JSDOM(`<div id="host"></div>`);
  const shadow = childDom.window.document.querySelector("#host").attachShadow({ mode: "open" });
  shadow.innerHTML = `<button class="next-btn">Next</button>`;
  const btn = shadow.querySelector(".next-btn");
  let btnScrolled = false;
  btn.scrollIntoView = () => { btnScrolled = true; };
  btn.getBoundingClientRect = () => ({ left: 20, top: 30, width: 80, height: 40 });

  const { cdpCalls } = setupEnv({
    tab: { id: 7, active: false, status: "complete", url: "https://jobs.example/apply", title: "Apply" },
    sendCommand: async (_target, method, params) => {
      if (method === "Input.dispatchMouseEvent" && params.type === "mouseReleased") {
        // Simulate Chrome delivering a trusted click to the probe listener.
        for (const p of Object.values(globalThis.__mahcodeClickProbes || {})) {
          p.fired = true;
          p.trusted = true;
        }
      }
      return {};
    },
    executeScript: async ({ target, func, args, files }) => {
      if (files) return []; // assertNotOverlay best-effort pageCall
      if (!target.documentIds) return [{ result: { ok: false } }];
      const docId = target.documentIds[0];
      const win = docId === "doc0" ? parentDom.window : childDom.window;
      const prevDoc = globalThis.document;
      const prevStyle = globalThis.getComputedStyle;
      globalThis.document = win.document;
      globalThis.getComputedStyle = win.getComputedStyle.bind(win);
      try {
        return [{ result: await func(...(args || [])) }];
      } finally {
        globalThis.document = prevDoc;
        globalThis.getComputedStyle = prevStyle;
      }
    },
  });

  const out = JSON.parse(await frameClick(7, { frameId: 3, selector: "button.next-btn", verify_ms: 40 }));
  assert.equal(iframeScrolled, true);
  assert.equal(btnScrolled, true);
  // offsetX = 100 + 2 + 4 = 106; btn center x = 20 + 40 = 60 -> 166
  // offsetY = 200 + 3 + 5 = 208; btn center y = 30 + 20 = 50 -> 258
  assert.deepEqual(out, { ok: true, frameId: 3, x: 166, y: 258, delivered: "input" });
  const mouseEvents = cdpCalls.filter((c) => c.method === "Input.dispatchMouseEvent");
  assert.deepEqual(
    mouseEvents.map((e) => [e.params.type, e.params.x, e.params.y]),
    [
      ["mouseMoved", 166, 258],
      ["mousePressed", 166, 258],
      ["mouseReleased", 166, 258],
    ],
  );
  // Inactive tab was woken via Page.setWebLifecycleState + FocusEmulation and restored afterwards.
  assert.ok(cdpCalls.some((c) => c.method === "Page.setWebLifecycleState" && c.params.state === "active"));
  assert.deepEqual(
    cdpCalls.filter((c) => c.method === "Emulation.setFocusEmulationEnabled").map((c) => c.params.enabled),
    [true, false],
  );

  await assert.rejects(frameClick(7, { frameId: 3, selector: "#missing" }), { directCode: "element_not_found" });
});

test("frameType inserts text via CDP Input.insertText and dispatches key events for ArrowDown/Enter/Tab", async () => {
  const { cdpCalls } = setupEnv();
  const out = JSON.parse(await frameType(7, { frameId: 0, text: "Rust Engineer", keys: ["ArrowDown", "Enter", "Tab"] }));
  assert.deepEqual(out, { ok: true, typed: 13, keys: ["ArrowDown", "Enter", "Tab"], delivered: "input" });

  const insert = cdpCalls.find((c) => c.method === "Input.insertText");
  assert.deepEqual(insert.params, { text: "Rust Engineer" });

  const keyEvents = cdpCalls.filter((c) => c.method === "Input.dispatchKeyEvent");
  assert.deepEqual(
    keyEvents.map((e) => `${e.params.type}:${e.params.key}`),
    [
      "rawKeyDown:ArrowDown",
      "keyUp:ArrowDown",
      "keyDown:Enter",
      "keyUp:Enter",
      "rawKeyDown:Tab",
      "keyUp:Tab",
    ],
  );
});

test("frameSetValue uses native prototype setter, resets React _valueTracker, and fires input/change in open shadow DOM", async () => {
  const dom = new JSDOM(`<div id="host"></div>`);
  const shadow = dom.window.document.querySelector("#host").attachShadow({ mode: "open" });
  shadow.innerHTML = `<input name="email" value="old" /><input type="checkbox" name="agree" /><select name="country"><option value="fi">Finland</option></select>`;

  const email = shadow.querySelector('input[name="email"]');
  const events = [];
  let trackerSet = null;
  email._valueTracker = { setValue: (v) => { trackerSet = v; } };
  email.addEventListener("input", (e) => events.push(`input:${e.bubbles}:${e.composed}:${email.value}`));
  email.addEventListener("change", (e) => events.push(`change:${e.bubbles}:${e.composed}:${email.value}`));

  setupEnv({
    executeScript: async ({ func, args }) => {
      const globals = {
        document: dom.window.document,
        Event: dom.window.Event,
        HTMLInputElement: dom.window.HTMLInputElement,
        HTMLTextAreaElement: dom.window.HTMLTextAreaElement,
        HTMLSelectElement: dom.window.HTMLSelectElement,
      };
      const prev = {};
      for (const [k, v] of Object.entries(globals)) { prev[k] = globalThis[k]; globalThis[k] = v; }
      try {
        return [{ result: await func(...args) }];
      } finally {
        for (const [k, v] of Object.entries(prev)) {
          if (v === undefined) delete globalThis[k];
          else globalThis[k] = v;
        }
      }
    },
  });

  const r1 = JSON.parse(await frameSetValue(7, { frameId: 3, selector: 'input[name="email"]', value: "ada@example.com" }));
  assert.equal(r1.ok, true);
  assert.equal(email.value, "ada@example.com");
  assert.equal(trackerSet, "old");
  assert.deepEqual(events, ["input:true:true:ada@example.com", "change:true:true:ada@example.com"]);

  await frameSetValue(7, { frameId: 3, selector: 'input[name="agree"]', value: true });
  assert.equal(shadow.querySelector('input[name="agree"]').checked, true);

  await frameSetValue(7, { frameId: 3, selector: 'select[name="country"]', value: "Finland" });
  assert.equal(shadow.querySelector('select[name="country"]').value, "fi");
});

test("frameUpload resolves backendNodeId in OOPIF shadow root and calls DOM.setFileInputFiles", async () => {
  const dom = new JSDOM(`<div id="host"></div>`);
  dom.window.document.querySelector("#host").attachShadow({ mode: "open" }).innerHTML = `<input type="file" id="cv" /><input type="text" id="txt" />`;

  const { cdpCalls, onDebuggerEvent } = setupEnv({
    sendCommand: async (target, method, params) => {
      if (method === "Target.setAutoAttach") {
        onDebuggerEvent.emit({ tabId: 7 }, "Target.attachedToTarget", { sessionId: "SID-UPLOAD", targetInfo: { type: "iframe", targetId: "T3", url: "https://ats.example/embed" } });
      }
      if (method === "Page.getFrameTree") return { frameTree: { frame: target.sessionId ? { id: "F3", url: "https://ats.example/embed" } : { id: "F0", url: "https://jobs.example/apply" } } };
      if (method === "Page.createIsolatedWorld") return { executionContextId: 77 };
      if (method === "Runtime.evaluate") {
        assert.deepEqual(target, { tabId: 7, sessionId: "SID-UPLOAD" });
        assert.equal(params.returnByValue, false);
        const prevDoc = globalThis.document;
        globalThis.document = dom.window.document;
        try {
          const el = (0, eval)(params.expression);
          return { result: { type: "object", subtype: "node", objectId: `OBJ:${el.id}` } };
        } catch (err) {
          return { exceptionDetails: { text: "Uncaught", exception: { description: err.message } } };
        } finally {
          globalThis.document = prevDoc;
        }
      }
      if (method === "Runtime.callFunctionOn") return { result: { value: [{ name: "cv.pdf", size: 123 }] } };
      if (method === "DOM.describeNode") {
        assert.equal(params.objectId, "OBJ:cv");
        return { node: { backendNodeId: 9001 } };
      }
      return {};
    },
  });

  const out = JSON.parse(await frameUpload(7, { frameId: 3, selector: "#cv", paths: ["/allowed/cv.pdf"] }));
  assert.deepEqual(out, { ok: true, frameId: 3, count: 1, files: [{ name: "cv.pdf", size: 123 }] });
  const setFiles = cdpCalls.find((c) => c.method === "DOM.setFileInputFiles");
  assert.deepEqual(setFiles.target, { tabId: 7, sessionId: "SID-UPLOAD" });
  assert.deepEqual(setFiles.params, { files: ["/allowed/cv.pdf"], backendNodeId: 9001 });
  assert.ok(!cdpCalls.some((c) => c.method === "Target.detachFromTarget"));

  await assert.rejects(frameUpload(7, { frameId: 3, selector: "#txt", paths: ["/allowed/cv.pdf"] }), { directCode: "invalid_element" });
  await assert.rejects(frameUpload(7, { frameId: 3, selector: "#missing", paths: ["/allowed/cv.pdf"] }), { directCode: "element_not_found" });
});

test("waitNavigation resolves on load completion and rejects with timeout", async () => {
  const { onTabUpdated, tabState } = setupEnv();
  const ctx = { session: "s-nav", isStopped: () => false };

  const pending = waitNavigation(7, { timeout_ms: 500, urlPattern: "/step2" }, ctx);
  setTimeout(() => {
    tabState.status = "loading";
    onTabUpdated.emit(7, { status: "loading" }, tabState);
    tabState.status = "complete";
    tabState.url = "https://jobs.example/step2";
    onTabUpdated.emit(7, { status: "complete", url: tabState.url }, tabState);
  }, 20);
  const res = JSON.parse(await pending);
  assert.equal(res.ok, true);
  assert.equal(res.url, "https://jobs.example/step2");

  await assert.rejects(waitNavigation(7, { timeout_ms: 40, urlPattern: "/never" }, ctx), { directCode: "timeout" });
});

test("waitNetworkIdle waits for in-flight requests to finish + idle_ms, ignores WebSocket, and times out cleanly", async () => {
  const { onDebuggerEvent } = setupEnv();
  const ctx = { session: "s-net", isStopped: () => false };

  // Start an HTTP fetch and a persistent WebSocket.
  await waitNetworkIdle(7, { idle_ms: 50, timeout_ms: 300 }, ctx); // attaches debugger
  onDebuggerEvent.emit({ tabId: 7 }, "Network.requestWillBeSent", { requestId: "ws1", type: "WebSocket", request: { method: "GET", url: "wss://x" } });
  onDebuggerEvent.emit({ tabId: 7 }, "Network.requestWillBeSent", { requestId: "r1", type: "Fetch", request: { method: "POST", url: "https://api.example/save" } });

  const start = Date.now();
  const idlePromise = waitNetworkIdle(7, { idle_ms: 60, timeout_ms: 500 }, ctx);
  setTimeout(() => {
    onDebuggerEvent.emit({ tabId: 7 }, "Network.loadingFinished", { requestId: "r1" });
  }, 40);
  const res = JSON.parse(await idlePromise);
  assert.equal(res.ok, true);
  assert.ok(Date.now() - start >= 80, "must wait for finish + idle_ms");

  // Hanging request causes timeout.
  onDebuggerEvent.emit({ tabId: 7 }, "Network.requestWillBeSent", { requestId: "r2", type: "XHR", request: { method: "GET", url: "https://api.example/slow" } });
  await assert.rejects(waitNetworkIdle(7, { idle_ms: 50, timeout_ms: 80 }, ctx), { directCode: "timeout" });
});

test("waitSelector polls shadow DOM in frame until element appears, or rejects with timeout", async () => {
  const dom = new JSDOM(`<div id="host"></div>`);
  const shadow = dom.window.document.querySelector("#host").attachShadow({ mode: "open" });
  const ctx = { session: "s-sel", isStopped: () => false };

  setupEnv({
    executeScript: async ({ func, args }) => {
      const prevDoc = globalThis.document;
      globalThis.document = dom.window.document;
      try {
        return [{ result: await func(...args) }];
      } finally {
        globalThis.document = prevDoc;
      }
    },
  });

  setTimeout(() => {
    shadow.innerHTML = `<span class="ready">Loaded</span>`;
  }, 45);
  const found = JSON.parse(await waitSelector(7, { frameId: 3, selector: ".ready", timeout_ms: 400, poll_ms: 25 }, ctx));
  assert.equal(found.ok, true);

  await assert.rejects(
    waitSelector(7, { frameId: 3, selector: ".never-appears", timeout_ms: 70, poll_ms: 25 }, ctx),
    { directCode: "timeout" },
  );
});


test("completed navigation returns immediately unless waiting for the next navigation", async () => {
  setupEnv();
  const ctx = { session: "s-complete" };
  assert.equal(JSON.parse(await waitNavigation(7, { timeout_ms: 50 }, ctx)).ok, true);
  await assert.rejects(waitNavigation(7, { timeout_ms: 30, waitForNext: true }, ctx), { directCode: "timeout" });
});

test("network idle resolves after a quiet window even without events", async () => {
  setupEnv();
  const start = Date.now();
  assert.equal(JSON.parse(await waitNetworkIdle(7, { idle_ms: 50, timeout_ms: 300 }, { session: "s-idle" })).ok, true);
  assert.ok(Date.now() - start >= 45);
});

test("network idle ignores extension requests", async () => {
  const { onDebuggerEvent } = setupEnv();
  const ctx = { session: "s-extension-net" };
  const pending = waitNetworkIdle(7, { idle_ms: 50, timeout_ms: 300 }, ctx);
  await new Promise((resolve) => setTimeout(resolve, 5));
  onDebuggerEvent.emit({ tabId: 7 }, "Network.requestWillBeSent", { requestId: "extension", type: "Other", request: { method: "GET", url: "chrome-extension://abc/foo" } });
  assert.equal(JSON.parse(await pending).ok, true);
});

test("network idle is not blocked by a cross-origin iframe document handed over to its child target", async () => {
  const { onDebuggerEvent } = setupEnv();
  const ctx = { session: "s-oopif-net" };
  await waitNetworkIdle(7, { idle_ms: 20, timeout_ms: 300 }, ctx); // attaches debugger
  // The iframe document starts on the parent; its finish arrives on the child process, if at all.
  onDebuggerEvent.emit({ tabId: 7 }, "Network.requestWillBeSent", { requestId: "doc-iframe", type: "Document", request: { method: "GET", url: "https://ats.example/embed" } });
  await assert.rejects(waitNetworkIdle(7, { idle_ms: 20, timeout_ms: 80 }, ctx), { directCode: "timeout" });
  onDebuggerEvent.emit({ tabId: 7 }, "Target.attachedToTarget", { sessionId: "SID-NET", targetInfo: { type: "iframe", targetId: "T9", url: "https://ats.example/embed" } });
  assert.equal(JSON.parse(await waitNetworkIdle(7, { idle_ms: 20, timeout_ms: 300 }, ctx)).ok, true);
  // A request of the child itself still counts until it finishes on the child session.
  onDebuggerEvent.emit({ tabId: 7, sessionId: "SID-NET" }, "Network.requestWillBeSent", { requestId: "child-xhr", type: "XHR", request: { method: "GET", url: "https://ats.example/api" } });
  const pending = waitNetworkIdle(7, { idle_ms: 20, timeout_ms: 300 }, ctx);
  setTimeout(() => onDebuggerEvent.emit({ tabId: 7, sessionId: "SID-NET" }, "Network.loadingFinished", { requestId: "child-xhr" }), 30);
  assert.equal(JSON.parse(await pending).ok, true);
});

test("direct frame click chooses a point outside the Stop overlay or reports occlusion", async () => {
  let fullyCovered = false;
  let docCall = 0;
  const { cdpCalls } = setupEnv({
    executeScript: async ({ target, args, files }) => {
      if (files) return [];
      if (target.documentIds) {
        docCall += 1;
        if (docCall === 1) return [{ result: { x: 100, y: 100, width: 100, height: 40 } }];
        if (docCall === 2) return [{ result: { armed: true } }];
        if (docCall === 3) return [{ result: { fired: true, trusted: true, navigated: false } }];
        return [{ result: true }];
      }
      if (args?.[0] === "overlayHit") {
        const { x } = args[1];
        return [{ result: { ok: fullyCovered || x > 80 } }];
      }
      return [{ result: { ok: false } }];
    },
  });
  const result = JSON.parse(await frameClick(7, { frameId: 0, selector: "#apply", verify_ms: 40 }));
  assert.equal(result.x, 51);
  assert.equal(result.delivered, "input");
  assert.ok(cdpCalls.some((c) => c.method === "Input.dispatchMouseEvent" && c.params.x === 51));
  fullyCovered = true;
  docCall = 0;
  await assert.rejects(frameClick(7, { frameId: 0, selector: "#apply", verify_ms: 40 }), { directCode: "occluded_by_stop_control" });
});

test("frameClick falls back to dom_click (including <option>) when CDP drops in hidden tab and rejects disabled buttons", async () => {
  const dom = new JSDOM(`
    <a id="apply" href="#applied">Apply</a>
    <select id="role"><option value="a">A</option><option id="opt-b" value="b">B</option></select>
    <button id="dead" disabled>Disabled</button>
  `);
  for (const el of dom.window.document.querySelectorAll("a, option, button")) {
    el.scrollIntoView = () => {};
    el.getBoundingClientRect = () => ({ left: 10, top: 10, width: 100, height: 30 });
  }
  let applyClicks = 0;
  dom.window.document.getElementById("apply").addEventListener("click", (e) => { e.preventDefault(); applyClicks++; });
  const selectEvents = [];
  const selectEl = dom.window.document.getElementById("role");
  selectEl.addEventListener("input", () => selectEvents.push(`input:${selectEl.value}`));
  selectEl.addEventListener("change", () => selectEvents.push(`change:${selectEl.value}`));

  // Mock sendCommand drops all mouse events (simulating a hidden tab that never delivered Input.*).
  setupEnv({
    tab: { id: 7, active: false, status: "complete", url: "https://jobs.example/apply", title: "Apply" },
    executeScript: async ({ target, func, args, files }) => {
      if (files) return [];
      if (!target.documentIds) return [{ result: { ok: false } }];
      const globals = {
        document: dom.window.document,
        Event: dom.window.Event,
        HTMLSelectElement: dom.window.HTMLSelectElement,
      };
      const prev = {};
      for (const [k, v] of Object.entries(globals)) { prev[k] = globalThis[k]; globalThis[k] = v; }
      try {
        return [{ result: await func(...(args || [])) }];
      } finally {
        for (const [k, v] of Object.entries(prev)) {
          if (v === undefined) delete globalThis[k];
          else globalThis[k] = v;
        }
      }
    },
  });

  const rLink = JSON.parse(await frameClick(7, { frameId: 0, selector: "#apply", verify_ms: 30 }));
  assert.equal(rLink.ok, true);
  assert.equal(rLink.delivered, "dom_click");
  assert.equal(applyClicks, 1);

  const rOpt = JSON.parse(await frameClick(7, { frameId: 0, selector: "#opt-b", verify_ms: 30 }));
  assert.equal(rOpt.ok, true);
  assert.equal(rOpt.delivered, "dom_click");
  assert.equal(selectEl.value, "b");
  assert.deepEqual(selectEvents, ["input:b", "change:b"]);

  await assert.rejects(
    frameClick(7, { frameId: 0, selector: "#dead", verify_ms: 30 }),
    { directCode: "input_not_delivered" },
  );
});

test("frameType wakes inactive tab, falls back to native setter when insertText drops, and rejects disabled inputs", async () => {
  const dom = new JSDOM(`<input id="city" value="" /><input id="locked" value="fixed" disabled />`);
  for (const el of dom.window.document.querySelectorAll("input")) {
    el.scrollIntoView = () => {};
    el.getBoundingClientRect = () => ({ left: 10, top: 10, width: 150, height: 30 });
  }
  const city = dom.window.document.getElementById("city");
  const events = [];
  city.addEventListener("input", () => events.push(`input:${city.value}`));
  city.addEventListener("change", () => events.push(`change:${city.value}`));
  city.addEventListener("keydown", (e) => events.push(`key:${e.key}`));

  const { cdpCalls } = setupEnv({
    tab: { id: 7, active: false, status: "complete", url: "https://jobs.example/apply", title: "Apply" },
    executeScript: async ({ target, func, args, files }) => {
      if (files) return [];
      if (!target.documentIds) return [{ result: { ok: false } }];
      const globals = {
        document: dom.window.document,
        Event: dom.window.Event,
        KeyboardEvent: dom.window.KeyboardEvent,
        HTMLInputElement: dom.window.HTMLInputElement,
        HTMLTextAreaElement: dom.window.HTMLTextAreaElement,
      };
      const prev = {};
      for (const [k, v] of Object.entries(globals)) { prev[k] = globalThis[k]; globalThis[k] = v; }
      try {
        return [{ result: await func(...(args || [])) }];
      } finally {
        for (const [k, v] of Object.entries(prev)) {
          if (v === undefined) delete globalThis[k];
          else globalThis[k] = v;
        }
      }
    },
  });

  const out = JSON.parse(await frameType(7, { frameId: 0, selector: "#city", text: "Helsinki", keys: ["Enter"] }));
  assert.equal(out.ok, true);
  assert.equal(out.delivered, "dom_set_value");
  assert.equal(city.value, "Helsinki");
  assert.ok(events.includes("input:Helsinki"));
  assert.ok(events.includes("change:Helsinki"));
  assert.ok(events.includes("key:Enter"));
  assert.deepEqual(
    cdpCalls.filter((c) => c.method === "Emulation.setFocusEmulationEnabled").map((c) => c.params.enabled),
    [true, false],
  );

  await assert.rejects(
    frameType(7, { frameId: 0, selector: "#locked", text: "Nope" }),
    { directCode: "input_not_delivered" },
  );
  await assert.rejects(
    frameSetValue(7, { frameId: 0, selector: "#locked", value: "Nope" }),
    { directCode: "input_not_delivered" },
  );
});

test("frameType re-attaches, keeps awake state consistent, and retries once on mid-command detach", async () => {
  const dom = new JSDOM(`<input id="candidate_phone" type="tel" value="" />`);
  const phone = dom.window.document.getElementById("candidate_phone");
  phone.scrollIntoView = () => {};
  phone.getBoundingClientRect = () => ({ left: 10, top: 10, width: 200, height: 34 });

  let insertCalls = 0;
  let onDetach;
  const env = setupEnv({
    tab: { id: 7, active: false, status: "complete", url: "https://jobs.example/apply", title: "Apply" },
    sendCommand: async (_target, method, params) => {
      if (method === "Input.insertText") {
        insertCalls += 1;
        if (insertCalls === 1) {
          onDetach.emit({ tabId: 7 }, "target_closed");
          throw new Error("Detached while handling command.");
        }
        phone.value += params.text;
      }
      return {};
    },
    executeScript: async ({ target, func, args, files }) => {
      if (files) return [];
      if (!target.documentIds) return [{ result: { ok: false } }];
      const globals = {
        document: dom.window.document,
        Event: dom.window.Event,
        KeyboardEvent: dom.window.KeyboardEvent,
        HTMLInputElement: dom.window.HTMLInputElement,
        HTMLTextAreaElement: dom.window.HTMLTextAreaElement,
      };
      const prev = {};
      for (const [k, v] of Object.entries(globals)) { prev[k] = globalThis[k]; globalThis[k] = v; }
      try {
        return [{ result: await func(...(args || [])) }];
      } finally {
        for (const [k, v] of Object.entries(prev)) {
          if (v === undefined) delete globalThis[k];
          else globalThis[k] = v;
        }
      }
    },
  });
  onDetach = env.onDebuggerDetach;

  const out = JSON.parse(await frameType(7, { frameId: 0, selector: "#candidate_phone", text: "+358401234567", clear: true }));
  assert.deepEqual(out, { ok: true, typed: 13, keys: [], delivered: "input" });
  assert.equal(phone.value, "+358401234567");
  assert.equal(insertCalls, 2);
  assert.equal(env.getAttachCalls(), 2);
  assert.equal(
    env.cdpCalls.filter((c) => c.method === "Page.setWebLifecycleState" && c.params.state === "active").length,
    2,
  );
  // First session detached before restore; second session cleanly enabled and restored focus emulation.
  assert.deepEqual(
    env.cdpCalls.filter((c) => c.method === "Emulation.setFocusEmulationEnabled").map((c) => c.params.enabled),
    [true, true, false],
  );

  // Subsequent call on the same inactive tab starts with clean awake depth (enabled then disabled).
  env.cdpCalls.length = 0;
  phone.value = "";
  const out2 = JSON.parse(await frameType(7, { frameId: 0, selector: "#candidate_phone", text: "+358409999999" }));
  assert.equal(out2.delivered, "input");
  assert.equal(phone.value, "+358409999999");
  assert.deepEqual(
    env.cdpCalls.filter((c) => c.method === "Emulation.setFocusEmulationEnabled").map((c) => c.params.enabled),
    [true, false],
  );
});

test("frameType falls back to dom_set_value when re-attach is blocked by a foreign chrome-extension:// iframe", async () => {
  const dom = new JSDOM(`<input id="candidate_phone" type="tel" value="" />`);
  const phone = dom.window.document.getElementById("candidate_phone");
  phone.scrollIntoView = () => {};
  phone.getBoundingClientRect = () => ({ left: 10, top: 10, width: 200, height: 34 });
  const events = [];
  phone.addEventListener("input", () => events.push(`input:${phone.value}`));
  phone.addEventListener("change", () => events.push(`change:${phone.value}`));

  const env = setupEnv({
    tab: { id: 7, active: false, status: "complete", url: "https://jobs.example/apply", title: "Apply" },
    attach: async (_target, _version, n) => {
      if (n >= 2) throw new Error("Cannot access a chrome-extension:// URL of different extension");
    },
    sendCommand: async (_target, method) => {
      if (method === "Input.insertText") throw new Error("Detached while handling command.");
      return {};
    },
    executeScript: async ({ target, func, args, files }) => {
      if (files) return [];
      if (!target.documentIds) return [{ result: { ok: false } }];
      const globals = {
        document: dom.window.document,
        Event: dom.window.Event,
        KeyboardEvent: dom.window.KeyboardEvent,
        HTMLInputElement: dom.window.HTMLInputElement,
        HTMLTextAreaElement: dom.window.HTMLTextAreaElement,
      };
      const prev = {};
      for (const [k, v] of Object.entries(globals)) { prev[k] = globalThis[k]; globalThis[k] = v; }
      try {
        return [{ result: await func(...(args || [])) }];
      } finally {
        for (const [k, v] of Object.entries(prev)) {
          if (v === undefined) delete globalThis[k];
          else globalThis[k] = v;
        }
      }
    },
  });

  const out = JSON.parse(await frameType(7, { frameId: 0, selector: "#candidate_phone", text: "+358401234567", clear: true }));
  assert.deepEqual(out, { ok: true, typed: 13, keys: [], delivered: "dom_set_value" });
  assert.equal(phone.value, "+358401234567");
  assert.deepEqual(events, ["input:+358401234567", "change:+358401234567"]);
  assert.equal(env.getAttachCalls(), 2);
});

test("frameClick re-attaches and retries once on debugger detach, and falls back to dom_click if detach persists", async () => {
  const dom = new JSDOM(`<button id="next">Next</button>`);
  const btn = dom.window.document.getElementById("next");
  btn.scrollIntoView = () => {};
  btn.getBoundingClientRect = () => ({ left: 10, top: 10, width: 100, height: 30 });
  let domClicks = 0;
  btn.addEventListener("click", () => { domClicks += 1; });

  let mousePressedCalls = 0;
  let persistDetach = false;
  const env = setupEnv({
    tab: { id: 7, active: false, status: "complete", url: "https://jobs.example/apply", title: "Apply" },
    attach: async (_target, _version, n) => {
      if (persistDetach && n > 2) throw new Error("Cannot access a chrome-extension:// URL of different extension");
    },
    sendCommand: async (_target, method, params) => {
      if (method === "Input.dispatchMouseEvent" && params.type === "mousePressed") {
        mousePressedCalls += 1;
        if (mousePressedCalls === 1 || persistDetach) {
          throw new Error("Debugger is not attached to the tab with id: 7.");
        }
      }
      if (method === "Input.dispatchMouseEvent" && params.type === "mouseReleased") {
        for (const p of Object.values(globalThis.__mahcodeClickProbes || {})) {
          p.fired = true;
          p.trusted = true;
        }
      }
      return {};
    },
    executeScript: async ({ target, func, args, files }) => {
      if (files) return [];
      if (!target.documentIds) return [{ result: { ok: false } }];
      const prevDoc = globalThis.document;
      globalThis.document = dom.window.document;
      try {
        return [{ result: await func(...(args || [])) }];
      } finally {
        globalThis.document = prevDoc;
      }
    },
  });

  const r1 = JSON.parse(await frameClick(7, { frameId: 0, selector: "#next", verify_ms: 40 }));
  assert.equal(r1.ok, true);
  assert.equal(r1.delivered, "input");
  assert.equal(env.getAttachCalls(), 2);
  assert.deepEqual(
    env.cdpCalls.filter((c) => c.method === "Emulation.setFocusEmulationEnabled").map((c) => c.params.enabled),
    [true, true, false],
  );

  // Persistent detach falls back cleanly to dom_click without stalling.
  persistDetach = true;
  const r2 = JSON.parse(await frameClick(7, { frameId: 0, selector: "#next", verify_ms: 500 }));
  assert.equal(r2.ok, true);
  assert.equal(r2.delivered, "dom_click");
  assert.equal(domClicks, 1);
});
