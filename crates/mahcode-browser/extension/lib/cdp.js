// Chrome DevTools Protocol through chrome.debugger: input, screenshots,
// evaluation, per-tab console / network buffers, and frame target routing.

export { modifierMask } from "./keymap.js";

const attached = new Set();
const attaching = new Map();
const awakeDepth = new Map(); // tabId -> nested withAwakeTab count
const sessionGen = new Map(); // tabId -> monotonic debugger session generation
const buffers = new Map(); // tabId -> { host, console: [], network: Map, inFlight: Map(requestId -> {url, type, since}), contexts: Map, netListeners: Set, childSessions: Map }
let listenersChrome = null;
const MAX_CONSOLE = 500;
const MAX_NETWORK = 500;
const IGNORED_IDLE_TYPES = new Set(["WebSocket", "EventSource"]);
// A request still "in flight" after this long is a long poll or a lost finish event; it must not block idle forever.
const STALE_IN_FLIGHT_MS = 30_000;
const DETACHED_ERROR_RE = /Detached while handling command|Debugger is not attached|Cannot access a chrome-extension:\/\/ URL of different extension/i;
const FOREIGN_EXTENSION_ERROR_RE = /Cannot access a chrome-extension:\/\/ URL of different extension/i;

export function isDebuggerDetachedError(error) {
  return DETACHED_ERROR_RE.test(String(error?.message || error || ""));
}

export function isForeignExtensionError(error) {
  return FOREIGN_EXTENSION_ERROR_RE.test(String(error?.message || error || ""));
}

/** Clear cached attachment, awake-depth, and child-session state for `tabId`. */
export function resetTabDebugger(tabId) {
  attached.delete(tabId);
  awakeDepth.delete(tabId);
  sessionGen.set(tabId, (sessionGen.get(tabId) || 0) + 1);
  const buffer = buffers.get(tabId);
  if (buffer) {
    buffer.contexts.clear();
    buffer.childSessions.clear();
    buffer.inFlight.clear();
    notifyNetwork(buffer);
  }
}

function ensureListeners() {
  if (typeof chrome === "undefined" || !chrome || listenersChrome === chrome) return;
  listenersChrome = chrome;
  attached.clear();
  if (chrome.debugger?.onDetach?.addListener) {
    chrome.debugger.onDetach.addListener((source) => {
      resetTabDebugger(source.tabId);
    });
  }
  if (chrome.tabs?.onRemoved?.addListener) {
    chrome.tabs.onRemoved.addListener((tabId) => {
      resetTabDebugger(tabId);
      buffers.delete(tabId);
      scales.delete(tabId);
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

export async function send(tabId, method, params = {}) {
  try {
    return await chrome.debugger.sendCommand({ tabId }, method, params);
  } catch (error) {
    if (isDebuggerDetachedError(error)) resetTabDebugger(tabId);
    throw error;
  }
}

/** Send a CDP command to the main tab target or a flattened child target session. */
export async function sendSession(tabId, sessionId, method, params = {}) {
  const target = sessionId ? { tabId, sessionId } : { tabId };
  try {
    return await chrome.debugger.sendCommand(target, method, params);
  } catch (error) {
    if (isDebuggerDetachedError(error)) {
      if (!sessionId || /Debugger is not attached/i.test(String(error?.message || error || ""))) {
        resetTabDebugger(tabId);
      } else {
        const buffer = buffers.get(tabId);
        if (buffer) {
          buffer.childSessions.delete(sessionId);
          for (const key of buffer.contexts.keys()) {
            if (key.startsWith(`${sessionId}:`)) buffer.contexts.delete(key);
          }
        }
      }
    }
    throw error;
  }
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
  awakeDepth.clear();
  sessionGen.clear();
  buffers.clear();
  scales.clear();
  listenersChrome = null;
}

/**
 * Best-effort blur of the active element across frames to dismiss transient
 * foreign-extension overlays (e.g. password-manager autofill iframes) that
 * block `chrome.debugger.attach` with "Cannot access a chrome-extension://".
 */
export async function dismissForeignExtensionOverlay(tabId) {
  if (!chrome.scripting?.executeScript) return;
  const blurActive = () => {
    const el = document.activeElement;
    if (el && el !== document.body && el !== document.documentElement && typeof el.blur === "function") {
      el.blur();
    }
  };
  try {
    await chrome.scripting.executeScript({ target: { tabId, allFrames: true }, func: blurActive });
  } catch {
    try {
      await chrome.scripting.executeScript({ target: { tabId }, func: blurActive });
    } catch {}
  }
}

/**
 * Run a CDP operation and, if Chrome detaches the debugger mid-command
 * ("Detached while handling command" / "Debugger is not attached" /
 * foreign-extension attach block), reset debugger state, re-attach, and retry once.
 */
export async function withDebuggerRetry(tabId, fn, { dismissOnForeignExt = false, retryDelayMs = 50 } = {}) {
  try {
    return await fn({ attempt: 0 });
  } catch (error) {
    if (!isDebuggerDetachedError(error)) throw error;
    resetTabDebugger(tabId);
    if (dismissOnForeignExt && isForeignExtensionError(error)) {
      await dismissForeignExtensionOverlay(tabId);
    }
    if (retryDelayMs > 0) {
      await new Promise((resolve) => setTimeout(resolve, retryDelayMs));
    }
    try {
      await attach(tabId);
    } catch (attachError) {
      if (dismissOnForeignExt && isForeignExtensionError(attachError)) {
        resetTabDebugger(tabId);
        await dismissForeignExtensionOverlay(tabId);
        if (retryDelayMs > 0) {
          await new Promise((resolve) => setTimeout(resolve, retryDelayMs));
        }
        await attach(tabId);
      } else {
        throw attachError;
      }
    }
    return fn({ attempt: 1 });
  }
}

/**
 * Wake an inactive (background) tab for CDP capture or Input.* dispatch
 * without activating it or stealing window focus, and restore focus emulation
 * when the outermost call finishes on the same debugger session.
 */
export async function withAwakeTab(tabId, fn) {
  let background = false;
  try {
    const info = await chrome.tabs.get(tabId);
    background = info?.active === false;
  } catch {}
  if (!background) return fn({ background: false });
  await attach(tabId);
  const gen = sessionGen.get(tabId) || 0;
  const prev = awakeDepth.get(tabId) || 0;
  awakeDepth.set(tabId, prev + 1);
  try {
    if (prev === 0) {
      await send(tabId, "Page.setWebLifecycleState", { state: "active" }).catch((error) => {
        if (isDebuggerDetachedError(error)) throw error;
      });
      await send(tabId, "Emulation.setFocusEmulationEnabled", { enabled: true }).catch((error) => {
        if (isDebuggerDetachedError(error)) throw error;
      });
    }
    return await fn({ background: true });
  } finally {
    if ((sessionGen.get(tabId) || 0) === gen) {
      const next = (awakeDepth.get(tabId) || 1) - 1;
      if (next <= 0) {
        awakeDepth.delete(tabId);
        if (attached.has(tabId)) {
          await send(tabId, "Emulation.setFocusEmulationEnabled", { enabled: false }).catch(() => {});
        }
      } else {
        awakeDepth.set(tabId, next);
      }
    }
  }
}

/** Snapshot auto-attached iframe sessions. */
export function childSessionsFor(tabId) {
  ensureListeners();
  return [...bufferFor(tabId).childSessions.values()];
}

// ---------------------------------------------------------------- screenshots

const MAX_EDGE = 1568; // long edge models handle without downscaling
const scales = new Map(); // tabId -> screenshot px per CSS px
const BLANK_GRID = 16;
const BLANK_SPREAD_THRESHOLD = 6;

export async function viewport(tabId) {
  const metrics = await cdp(tabId, "Page.getLayoutMetrics");
  const v = metrics.cssVisualViewport || metrics.visualViewport || {};
  return {
    width: Math.max(1, Math.round(v.clientWidth || 1280)),
    height: Math.max(1, Math.round(v.clientHeight || 720)),
    pageX: Number(v.pageX) || 0,
    pageY: Number(v.pageY) || 0,
  };
}

/**
 * Sample a 16×16 grid across an RGBA pixel buffer and report blank when every
 * RGB channel's (max - min) spread is below `minSpread` (default 6). Skips the
 * bottom-right Stop badge region on normal viewports so the overlay alone
 * cannot mask an otherwise blank background capture.
 */
export function isBlankPixels(pixels, width, height, { grid = BLANK_GRID, minSpread = BLANK_SPREAD_THRESHOLD, ignoreBadge = true } = {}) {
  if (!pixels || width <= 0 || height <= 0) return true;
  let minR = 255, maxR = 0, minG = 255, maxG = 0, minB = 255, maxB = 0;
  let sampled = 0;
  const skipBadge = ignoreBadge && width >= 400 && height >= 200;
  for (let gy = 0; gy < grid; gy++) {
    const y = Math.min(height - 1, Math.floor(((gy + 0.5) * height) / grid));
    for (let gx = 0; gx < grid; gx++) {
      const x = Math.min(width - 1, Math.floor(((gx + 0.5) * width) / grid));
      if (skipBadge && x >= width - 260 && y >= height - 56) continue;
      const i = (y * width + x) * 4;
      const r = pixels[i], g = pixels[i + 1], b = pixels[i + 2];
      if (r < minR) minR = r; if (r > maxR) maxR = r;
      if (g < minG) minG = g; if (g > maxG) maxG = g;
      if (b < minB) minB = b; if (b > maxB) maxB = b;
      sampled += 1;
    }
  }
  if (sampled === 0) return true;
  return (maxR - minR) < minSpread && (maxG - minG) < minSpread && (maxB - minB) < minSpread;
}

async function renderPngToCanvas(pngBase64, width, height) {
  const bytes = Uint8Array.from(atob(pngBase64), (c) => c.charCodeAt(0));
  const bitmap = await createImageBitmap(new Blob([bytes], { type: "image/png" }));
  const canvas = new OffscreenCanvas(width, height);
  const context = canvas.getContext("2d");
  context.imageSmoothingQuality = "high";
  context.drawImage(bitmap, 0, 0, width, height);
  bitmap.close();
  return { canvas, context };
}

async function canvasToJpegBase64(canvas) {
  const blob = await canvas.convertToBlob({ type: "image/jpeg", quality: 0.8 });
  const buffer = new Uint8Array(await blob.arrayBuffer());
  let binary = "";
  for (let i = 0; i < buffer.length; i += 0x8000) binary += String.fromCharCode(...buffer.subarray(i, i + 0x8000));
  return btoa(binary);
}

/**
 * Capture a background (inactive) tab without activating it or stealing focus.
 * Tries three CDP strategies in order and rejects with `blank_capture` if every
 * capture still has uniform colour spread < 6 across the sampled 16×16 grid.
 */
async function captureBackgroundCanvas(tabId, view, clip, region, width, height) {
  const strategies = [
    // 1. Direct viewport surface capture (avoids captureBeyondViewport's internal
    //    device-metrics resize, which can blank out hidden OOPIFs).
    async () => {
      const params = { format: "png", fromSurface: true, captureBeyondViewport: false };
      if (region) params.clip = { ...clip, scale: 1 };
      return cdp(tabId, "Page.captureScreenshot", params);
    },
    // 2. Beyond-viewport capture at the current scroll offset (forces main-frame
    //    begin-frame / rAF paint on hidden tabs that never painted yet).
    async () => {
      const docClip = {
        x: clip.x + view.pageX,
        y: clip.y + view.pageY,
        width: clip.width,
        height: clip.height,
        scale: 1,
      };
      return cdp(tabId, "Page.captureScreenshot", {
        format: "png",
        clip: docClip,
        fromSurface: true,
        captureBeyondViewport: true,
      });
    },
    // 3. Explicit device-metrics override to force layout/surface allocation, then
    //    viewport surface capture (captureBeyondViewport: false).
    async () => {
      await cdp(tabId, "Emulation.setDeviceMetricsOverride", {
        width: view.width,
        height: view.height,
        deviceScaleFactor: 1,
        mobile: false,
      });
      try {
        const params = { format: "png", fromSurface: true, captureBeyondViewport: false };
        if (region) params.clip = { ...clip, scale: 1 };
        return await cdp(tabId, "Page.captureScreenshot", params);
      } finally {
        if (attached.has(tabId)) {
          await send(tabId, "Emulation.clearDeviceMetricsOverride").catch(() => {});
        }
      }
    },
  ];

  return withAwakeTab(tabId, async () => {
    for (const attempt of strategies) {
      let shot;
      try {
        shot = await attempt();
      } catch (error) {
        if (isDebuggerDetachedError(error)) throw error;
        continue;
      }
      if (!shot || !shot.data) continue;
      const { canvas, context } = await renderPngToCanvas(shot.data, width, height);
      const pixels = context.getImageData(0, 0, width, height).data;
      if (!isBlankPixels(pixels, width, height)) {
        return canvas;
      }
    }
    throw Object.assign(
      new Error("Inactive tab screenshot is blank (16x16 colour spread < 6 across all background capture strategies); Chrome did not render the hidden tab surface."),
      { directCode: "blank_capture" },
    );
  });
}

/** Screenshot (or a zoomed region) in image pixels; remembers the scale. */
export async function screenshot(tabId, region) {
  return withDebuggerRetry(
    tabId,
    async () => {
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
      const width = Math.max(1, Math.round(clip.width * scale));
      const height = Math.max(1, Math.round(clip.height * scale));
      const background = !(await chrome.tabs.get(tabId)).active;
      let canvas;
      if (background) {
        canvas = await captureBackgroundCanvas(tabId, view, clip, region, width, height);
      } else {
        // Capture at device resolution, then resize in the worker: CDP ignores
        // clip.scale below the device pixel ratio on Retina screens.
        const shot = await cdp(tabId, "Page.captureScreenshot", {
          format: "png",
          clip: { ...clip, scale: 1 },
          fromSurface: true,
          captureBeyondViewport: false,
        });
        ({ canvas } = await renderPngToCanvas(shot.data, width, height));
      }
      return { data: await canvasToJpegBase64(canvas), width, height };
    },
    { dismissOnForeignExt: true },
  );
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
