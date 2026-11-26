// Chrome DevTools Protocol through chrome.debugger: input, screenshots,
// evaluation, per-tab console / network buffers, and frame target routing.

export { modifierMask } from "./keymap.js";

const attached = new Set();
const attaching = new Map();
const buffers = new Map(); // tabId -> { host, console: [], network: Map, inFlight: Map(requestId -> {url, type, since}), contexts: Map, netListeners: Set, childSessions: Map }
let listenersChrome = null;
const MAX_CONSOLE = 500;
const MAX_NETWORK = 500;
const IGNORED_IDLE_TYPES = new Set(["WebSocket", "EventSource"]);
// A request still "in flight" after this long is a long poll or a lost finish event; it must not block idle forever.
const STALE_IN_FLIGHT_MS = 30_000;

function ensureListeners() {
  if (typeof chrome === "undefined" || !chrome || listenersChrome === chrome) return;
  listenersChrome = chrome;
  attached.clear();
  if (chrome.debugger?.onDetach?.addListener) {
    chrome.debugger.onDetach.addListener((source) => {
      attached.delete(source.tabId);
      const buffer = buffers.get(source.tabId);
      if (buffer) {
        buffer.contexts.clear();
        buffer.childSessions.clear();
        buffer.inFlight.clear();
        notifyNetwork(buffer);
      }
    });
  }
  if (chrome.tabs?.onRemoved?.addListener) {
    chrome.tabs.onRemoved.addListener((tabId) => {
      attached.delete(tabId);
      buffers.delete(tabId);
    });
  }
  if (chrome.tabs?.onUpdated?.addListener) {
    chrome.tabs.onUpdated.addListener((tabId, info) => {
      if (!info.url) return;
      let host = "";
      try {
        host = new URL(info.url).host;
      } catch {}
      const buffer = bufferFor(tabId);
      if (buffer.host && buffer.host !== host) {
        buffer.console = [];
        buffer.network.clear();
        buffer.inFlight.clear();
        notifyNetwork(buffer);
      }
      buffer.host = host;
    });
  }
  if (chrome.debugger?.onEvent?.addListener) {
    chrome.debugger.onEvent.addListener(onDebuggerEvent);
  }
}

function bufferFor(tabId) {
  if (!buffers.has(tabId)) {
    buffers.set(tabId, {
      host: "",
      console: [],
      network: new Map(),
      inFlight: new Map(),
      contexts: new Map(), // `${sessionId}:${cdpFrameId}` -> executionContextId
      netListeners: new Set(),
      childSessions: new Map(), // sessionId -> target and initialization
    });
  }
  return buffers.get(tabId);
}

function notifyNetwork(buffer) {
  for (const fn of buffer.netListeners) {
    try { fn(); } catch {}
  }
}

export async function attach(tabId) {
  ensureListeners();
  if (attached.has(tabId)) return;
  if (attaching.has(tabId)) return attaching.get(tabId);
  const pending = initializeAttach(tabId);
  attaching.set(tabId, pending);
  try { return await pending; } finally { attaching.delete(tabId); }
}

async function initializeAttach(tabId) {
  try {
    await chrome.debugger.attach({ tabId }, "1.3");
  } catch (error) {
    if (!/already attached/i.test(String(error && error.message))) {
      throw new Error(`Cannot control this tab (${error.message || error}). Browser pages such as chrome:// cannot be automated.`);
    }
  }
  try {
    await send(tabId, "Target.setAutoAttach", {
      autoAttach: true,
      waitForDebuggerOnStart: false,
      flatten: true,
    });
    await send(tabId, "Page.enable");
    await send(tabId, "Runtime.enable");
    await send(tabId, "Network.enable");
    attached.add(tabId);
  } catch (error) {
    attached.delete(tabId);
    throw error;
  }
}

export function send(tabId, method, params = {}) {
  return chrome.debugger.sendCommand({ tabId }, method, params);
}

/** Send a CDP command to the main tab target or a flattened child target session. */
export function sendSession(tabId, sessionId, method, params = {}) {
  const target = sessionId ? { tabId, sessionId } : { tabId };
  return chrome.debugger.sendCommand(target, method, params);
}

/** Attach (once) and send. */
export async function cdp(tabId, method, params = {}) {
  await attach(tabId);
  return send(tabId, method, params);
}

/** Attach (once) and send on a specific flattened session (or main target if null). */
export async function cdpSession(tabId, sessionId, method, params = {}) {
  await attach(tabId);
  return sendSession(tabId, sessionId, method, params);
}

function remoteValue(arg) {
  if (!arg) return "";
  if (arg.type === "string") return arg.value;
  if ("value" in arg) return JSON.stringify(arg.value);
  return arg.description || arg.type;
}

function onDebuggerEvent(source, method, params) {
  const tabId = source.tabId;
  if (tabId === undefined) return;
  const sessionKey = source.sessionId || "";
  const buffer = bufferFor(tabId);

  if (method === "Target.attachedToTarget") {
    const info = params.targetInfo;
    if (info?.type === "iframe") {
      const sessionId = params.sessionId;
      const ready = sendSession(tabId, sessionId, "Runtime.enable").then(() => null, (e) => String(e?.message || e));
      // Without Network on the child, an out-of-process iframe's own requests (and the finish of its
      // document request, which starts on the parent) are never seen and network idle never comes.
      sendSession(tabId, sessionId, "Network.enable").catch(() => {});
      buffer.childSessions.set(sessionId, { ...info, sessionId, ready });
      // The iframe document request started on the parent is handed over to the child process.
      let handedOver = false;
      for (const [id, req] of buffer.inFlight) {
        if (req.type === "Document" && req.url === info.url) {
          buffer.inFlight.delete(id);
          handedOver = true;
        }
      }
      if (handedOver) notifyNetwork(buffer);
    }
  } else if (method === "Target.detachedFromTarget") {
    buffer.childSessions.delete(params.sessionId);
    for (const key of buffer.contexts.keys()) {
      if (key.startsWith(`${params.sessionId}:`)) buffer.contexts.delete(key);
    }
  } else if (method === "Runtime.executionContextCreated") {
    const ctx = params && params.context;
    const aux = ctx && ctx.auxData;
    if (ctx && aux && aux.isDefault && aux.frameId) {
      buffer.contexts.set(`${sessionKey}:${aux.frameId}`, ctx.id);
    }
  } else if (method === "Runtime.executionContextDestroyed") {
    const deadId = params && params.executionContextId;
    for (const [k, id] of buffer.contexts) {
      if (id === deadId && k.startsWith(`${sessionKey}:`)) buffer.contexts.delete(k);
    }
  } else if (method === "Runtime.executionContextsCleared") {
    for (const k of Array.from(buffer.contexts.keys())) {
      if (k.startsWith(`${sessionKey}:`)) buffer.contexts.delete(k);
    }
  } else if (method === "Runtime.consoleAPICalled") {
    buffer.console.push({ level: params.type, text: params.args.map(remoteValue).join(" "), time: Date.now() });
  } else if (method === "Runtime.exceptionThrown") {
    const d = params.exceptionDetails;
    buffer.console.push({ level: "error", text: (d.exception && d.exception.description) || d.text, time: Date.now() });
  } else if (method === "Network.requestWillBeSent") {
    buffer.network.set(params.requestId, {
      requestId: params.requestId,
      method: params.request.method,
      url: params.request.url,
      type: params.type || "",
      status: null,
    });
    if (!IGNORED_IDLE_TYPES.has(params.type || "") && !String(params.request.url || "").startsWith("chrome-extension://")) {
      buffer.inFlight.set(params.requestId, { url: String(params.request.url || ""), type: params.type || "", since: Date.now() });
      notifyNetwork(buffer);
    }
  } else if (method === "Network.responseReceived") {
    if (IGNORED_IDLE_TYPES.has(params.type || "") && buffer.inFlight.delete(params.requestId)) notifyNetwork(buffer);
    const entry = buffer.network.get(params.requestId);
    if (entry) {
      entry.status = params.response.status;
      entry.mimeType = params.response.mimeType;
    }
  } else if (method === "Network.loadingFinished") {
    if (buffer.inFlight.delete(params.requestId)) notifyNetwork(buffer);
  } else if (method === "Network.loadingFailed") {
    const entry = buffer.network.get(params.requestId);
    if (entry) entry.status = `failed: ${params.errorText}`;
    if (buffer.inFlight.delete(params.requestId)) notifyNetwork(buffer);
  }
  if (buffer.console.length > MAX_CONSOLE) buffer.console.splice(0, buffer.console.length - MAX_CONSOLE);
  if (buffer.network.size > MAX_NETWORK) buffer.network.delete(buffer.network.keys().next().value);
}

ensureListeners();

export function consoleBuffer(tabId) {
  return bufferFor(tabId).console;
}

export function networkBuffer(tabId) {
  return bufferFor(tabId).network;
}

export function inFlightCount(tabId) {
  ensureListeners();
  const inFlight = bufferFor(tabId).inFlight;
  const cutoff = Date.now() - STALE_IN_FLIGHT_MS;
  for (const [id, req] of inFlight) if (req.since < cutoff) inFlight.delete(id);
  return inFlight.size;
}

export function subscribeNetwork(tabId, listener) {
  ensureListeners();
  const buffer = bufferFor(tabId);
  buffer.netListeners.add(listener);
  return () => buffer.netListeners.delete(listener);
}

export function executionContextFor(tabId, cdpFrameId, sessionId = "") {
  ensureListeners();
  return bufferFor(tabId).contexts.get(`${sessionId || ""}:${cdpFrameId}`) ?? null;
}

/** Reset internal CDP state (for unit tests with fresh chrome stubs). */
export function resetCdpState() {
  attached.clear();
  attaching.clear();
  buffers.clear();
  listenersChrome = null;
}

/** Snapshot auto-attached iframe sessions. */
export function childSessionsFor(tabId) {
  ensureListeners();
  return [...bufferFor(tabId).childSessions.values()];
}

// ---------------------------------------------------------------- screenshots

const MAX_EDGE = 1568; // long edge models handle without downscaling
const scales = new Map(); // tabId -> screenshot px per CSS px

export async function viewport(tabId) {
  const metrics = await cdp(tabId, "Page.getLayoutMetrics");
  const v = metrics.cssVisualViewport || metrics.visualViewport;
  return { width: Math.round(v.clientWidth), height: Math.round(v.clientHeight) };
}

/** Screenshot (or a zoomed region) in image pixels; remembers the scale. */
export async function screenshot(tabId, region) {
  const view = await viewport(tabId);
  let clip = { x: 0, y: 0, width: view.width, height: view.height };
  let scale = Math.min(1, MAX_EDGE / Math.max(view.width, view.height));
  if (region) {
    const s = scales.get(tabId) || 1;
    const [x0, y0, x1, y1] = region.map((n) => n / s);
    clip = { x: x0, y: y0, width: Math.max(1, x1 - x0), height: Math.max(1, y1 - y0) };
    scale = Math.min(2, MAX_EDGE / Math.max(clip.width, clip.height));
  } else {
    scales.set(tabId, scale);
  }
  // Capture at device resolution, then resize in the worker: CDP ignores
  // clip.scale below the device pixel ratio on Retina screens.
  const background = !(await chrome.tabs.get(tabId)).active;
  if (background) await cdp(tabId, "Emulation.setFocusEmulationEnabled", { enabled: true });
  let shot;
  try {
    shot = await cdp(tabId, "Page.captureScreenshot", {
      format: "png", clip: { ...clip, scale: 1 },
      fromSurface: true, captureBeyondViewport: background,
    });
  } finally {
    if (background) await cdp(tabId, "Emulation.setFocusEmulationEnabled", { enabled: false });
  }
  const width = Math.max(1, Math.round(clip.width * scale));
  const height = Math.max(1, Math.round(clip.height * scale));
  return { data: await toJpeg(shot.data, width, height, background), width, height };
}

async function toJpeg(pngBase64, width, height, checkBlank) {
  const bytes = Uint8Array.from(atob(pngBase64), (c) => c.charCodeAt(0));
  const bitmap = await createImageBitmap(new Blob([bytes], { type: "image/png" }));
  const canvas = new OffscreenCanvas(width, height);
  const context = canvas.getContext("2d");
  context.imageSmoothingQuality = "high";
  context.drawImage(bitmap, 0, 0, width, height);
  bitmap.close();
  if (checkBlank) {
    const pixels = context.getImageData(0, 0, width, height).data;
    const first = pixels.slice(0, 4);
    let uniform = true;
    for (let y = 0; y < height && uniform; y += Math.max(1, Math.floor(height / 64))) {
      for (let x = 0; x < width; x += Math.max(1, Math.floor(width / 64))) {
        const i = (y * width + x) * 4;
        if (pixels[i] !== first[0] || pixels[i + 1] !== first[1] || pixels[i + 2] !== first[2] || pixels[i + 3] !== first[3]) { uniform = false; break; }
      }
    }
    if (uniform) throw Object.assign(new Error("Inactive tab screenshot is uniformly blank."), { directCode: "blank_capture" });
  }
  const blob = await canvas.convertToBlob({ type: "image/jpeg", quality: 0.8 });
  const buffer = new Uint8Array(await blob.arrayBuffer());
  let binary = "";
  for (let i = 0; i < buffer.length; i += 0x8000) binary += String.fromCharCode(...buffer.subarray(i, i + 0x8000));
  return btoa(binary);
}

/** Screenshot coordinates → CSS pixels. */
export function toCss(tabId, [x, y]) {
  const s = scales.get(tabId) || 1;
  return [x / s, y / s];
}

// ---------------------------------------------------------------- input

export async function mouseClick(tabId, [x, y], { button = "left", clickCount = 1, modifiers = 0 } = {}) {
  await cdp(tabId, "Input.dispatchMouseEvent", { type: "mouseMoved", x, y, modifiers });
  for (let i = 1; i <= clickCount; i++) {
    await send(tabId, "Input.dispatchMouseEvent", { type: "mousePressed", x, y, button, clickCount: i, modifiers });
    await send(tabId, "Input.dispatchMouseEvent", { type: "mouseReleased", x, y, button, clickCount: i, modifiers });
  }
}

export async function mouseMove(tabId, [x, y]) {
  await cdp(tabId, "Input.dispatchMouseEvent", { type: "mouseMoved", x, y });
}

export async function mouseDrag(tabId, [x0, y0], [x1, y1]) {
  await cdp(tabId, "Input.dispatchMouseEvent", { type: "mouseMoved", x: x0, y: y0 });
  await send(tabId, "Input.dispatchMouseEvent", { type: "mousePressed", x: x0, y: y0, button: "left", clickCount: 1 });
  const steps = 10;
  for (let i = 1; i <= steps; i++) {
    const x = x0 + ((x1 - x0) * i) / steps;
    const y = y0 + ((y1 - y0) * i) / steps;
    await send(tabId, "Input.dispatchMouseEvent", { type: "mouseMoved", x, y, button: "left", buttons: 1 });
  }
  await send(tabId, "Input.dispatchMouseEvent", { type: "mouseReleased", x: x1, y: y1, button: "left", clickCount: 1 });
}

export async function wheel(tabId, [x, y], deltaX, deltaY) {
  await cdp(tabId, "Input.dispatchMouseEvent", { type: "mouseWheel", x, y, deltaX, deltaY });
}

export async function insertText(tabId, text) {
  await cdp(tabId, "Input.insertText", { text });
}
