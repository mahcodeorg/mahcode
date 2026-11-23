// mahcode browser control — service worker.
//
// Connects to the native host (`mahcode browser host`), receives
// {id, tool, args, session} requests and answers {id, result} / {id, error}.
// Tool results use MCP content: [{type:"text"}, {type:"image", data, mimeType}].

import { TOOLS, resolveToolName } from "./lib/tools.js";

const HOST_NAME = "dev.mahcode.browser";
const RETRY_MS = [1000, 2000, 5000, 15000, 30000];

let port = null;
let retry = 0;
let lastError = "";

function browserName() {
  const brands = (navigator.userAgentData && navigator.userAgentData.brands) || [];
  const real = brands.find((b) => !/Not.?A.?Brand|Chromium/i.test(b.brand));
  if (navigator.brave) return "Brave";
  return real ? real.brand : "Chromium";
}

function browserVersion() {
  const match = navigator.userAgent.match(/Chrome\/([\d.]+)/);
  return match ? match[1] : "";
}

function connect() {
  if (port) return;
  try {
    port = chrome.runtime.connectNative(HOST_NAME);
  } catch (error) {
    lastError = String(error);
    scheduleReconnect();
    return;
  }
  port.onMessage.addListener(onRequest);
  port.onDisconnect.addListener(() => {
    lastError = (chrome.runtime.lastError && chrome.runtime.lastError.message) || "host disconnected";
    port = null;
    scheduleReconnect();
  });
  port.postMessage({
    type: "hello",
    name: browserName(),
    version: browserVersion(),
    extension_version: chrome.runtime.getManifest().version,
  });
  retry = 0;
  lastError = "";
}

function scheduleReconnect() {
  const delay = RETRY_MS[Math.min(retry, RETRY_MS.length - 1)];
  retry += 1;
  setTimeout(connect, delay);
}

async function onRequest(message) {
  if (!message || typeof message.id !== "number") return;
  const reply = await runTool(message.tool, message.args || {}, message.session || "default");
  reply.id = message.id;
  try {
    port && port.postMessage(reply);
  } catch (error) {
    console.warn("mahcode: reply failed", error);
  }
}

/** Run one tool and wrap its outcome as a protocol reply (never throws). */
export async function runTool(name, args, session) {
  const tool = TOOLS[resolveToolName(name)];
  if (!tool) return { error: `unknown browser tool: ${name}` };
  try {
    const content = await tool(args, { session, runTool });
    return { result: { content: Array.isArray(content) ? content : [text(content)] } };
  } catch (error) {
    const content = error && Array.isArray(error.content) ? error.content : [text(error && error.message ? error.message : String(error))];
    return { result: { content, isError: true } };
  }
}

function text(value) {
  return { type: "text", text: typeof value === "string" ? value : JSON.stringify(value, null, 2) };
}

// Popup status / manual reconnect.
chrome.runtime.onMessage.addListener((message, _sender, sendResponse) => {
  if (message && message.type === "status") {
    sendResponse({ connected: Boolean(port), error: lastError });
  } else if (message && message.type === "reconnect") {
    retry = 0;
    connect();
    setTimeout(() => sendResponse({ connected: Boolean(port), error: lastError }), 500);
    return true;
  }
  return false;
});

// The alarm wakes a suspended worker so a dropped link comes back.
chrome.alarms.create("mahcode-keepalive", { periodInMinutes: 1 });
chrome.alarms.onAlarm.addListener(() => connect());
chrome.runtime.onStartup.addListener(connect);
chrome.runtime.onInstalled.addListener(connect);
connect();
