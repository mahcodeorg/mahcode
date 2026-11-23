// Chrome DevTools Protocol through chrome.debugger: input, screenshots,
// evaluation, and per-tab console / network buffers.

const attached = new Set();
const buffers = new Map(); // tabId -> { host, console: [], network: Map }
const MAX_CONSOLE = 500;
const MAX_NETWORK = 500;

function bufferFor(tabId) {
  if (!buffers.has(tabId)) buffers.set(tabId, { host: "", console: [], network: new Map() });
  return buffers.get(tabId);
}

export async function attach(tabId) {
  if (attached.has(tabId)) return;
  try {
    await chrome.debugger.attach({ tabId }, "1.3");
  } catch (error) {
    if (!/already attached/i.test(String(error && error.message))) {
      throw new Error(`Cannot control this tab (${error.message || error}). Browser pages such as chrome:// cannot be automated.`);
    }
  }
  attached.add(tabId);
  await send(tabId, "Page.enable");
  await send(tabId, "Runtime.enable");
  await send(tabId, "Network.enable");
}

export function send(tabId, method, params = {}) {
  return chrome.debugger.sendCommand({ tabId }, method, params);
}

/** Attach (once) and send. */
export async function cdp(tabId, method, params = {}) {
  await attach(tabId);
  return send(tabId, method, params);
}

chrome.debugger.onDetach.addListener((source) => attached.delete(source.tabId));
chrome.tabs.onRemoved.addListener((tabId) => {
  attached.delete(tabId);
  buffers.delete(tabId);
});

// Buffers reset when the tab moves to another host.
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
  }
  buffer.host = host;
});

function remoteValue(arg) {
  if (!arg) return "";
  if (arg.type === "string") return arg.value;
  if ("value" in arg) return JSON.stringify(arg.value);
  return arg.description || arg.type;
}

chrome.debugger.onEvent.addListener((source, method, params) => {
  const tabId = source.tabId;
  if (tabId === undefined) return;
  const buffer = bufferFor(tabId);
  if (method === "Runtime.consoleAPICalled") {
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
  } else if (method === "Network.responseReceived") {
    const entry = buffer.network.get(params.requestId);
    if (entry) {
      entry.status = params.response.status;
      entry.mimeType = params.response.mimeType;
    }
  } else if (method === "Network.loadingFailed") {
    const entry = buffer.network.get(params.requestId);
    if (entry) entry.status = `failed: ${params.errorText}`;
  }
  if (buffer.console.length > MAX_CONSOLE) buffer.console.splice(0, buffer.console.length - MAX_CONSOLE);
  if (buffer.network.size > MAX_NETWORK) buffer.network.delete(buffer.network.keys().next().value);
});

export function consoleBuffer(tabId) {
  return bufferFor(tabId).console;
}

export function networkBuffer(tabId) {
  return bufferFor(tabId).network;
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
  const shot = await cdp(tabId, "Page.captureScreenshot", {
    format: "png",
    clip: { ...clip, scale: 1 },
    captureBeyondViewport: false,
  });
  const width = Math.max(1, Math.round(clip.width * scale));
  const height = Math.max(1, Math.round(clip.height * scale));
  return { data: await toJpeg(shot.data, width, height), width, height };
}

async function toJpeg(pngBase64, width, height) {
  const bytes = Uint8Array.from(atob(pngBase64), (c) => c.charCodeAt(0));
  const bitmap = await createImageBitmap(new Blob([bytes], { type: "image/png" }));
  const canvas = new OffscreenCanvas(width, height);
  const context = canvas.getContext("2d");
  context.imageSmoothingQuality = "high";
  context.drawImage(bitmap, 0, 0, width, height);
  bitmap.close();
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

const BUTTON_MODIFIERS = { alt: 1, ctrl: 2, control: 2, cmd: 4, meta: 4, command: 4, shift: 8 };

export function modifierMask(text) {
  if (!text) return 0;
  return text
    .toLowerCase()
    .split("+")
    .reduce((mask, part) => mask | (BUTTON_MODIFIERS[part.trim()] || 0), 0);
}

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
