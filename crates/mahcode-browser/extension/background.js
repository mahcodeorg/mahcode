// mahcode browser control — service worker.
//
// Connects to the native host (`mahcode browser host`), receives
// {id, tool, args, session} requests and answers {id, result} / {id, error}.
// Tool results use MCP content: [{type:"text"}, {type:"image", data, mimeType}].
//
// Stop: the page overlay or the popup sends {type:"stop"}; the worker finds
// the tab's session from its tab group and posts the unsolicited native
// message {type:"stop", session}, which the host turns into a daemon cancel.

import { agentInputActive, isStopped, markStopped, whenStopped } from "./lib/control.js";
import { markStopped as showStopped } from "./lib/page.js";
import { EXTENSION_CAPABILITIES, handleReloadMessage } from "./lib/reload.js";
import { isSessionId } from "./lib/stop.js";
import { groupTabs, sessionForTab, sessionGroup } from "./lib/tabs.js";
import { TOOLS, resolveToolName } from "./lib/tools.js";

const STOPPED = "stopped by user";

const HOST_NAME = "dev.mahcode.browser";
const RETRY_MS = [1000, 2000, 5000, 15000, 30000];

let port = null;
let retry = 0;
let lastError = "";
let reloading = false;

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
    if (!reloading) scheduleReconnect();
  });
  port.postMessage({
    type: "hello",
    name: browserName(),
    version: browserVersion(),
    extension_version: chrome.runtime.getManifest().version,
    capabilities: EXTENSION_CAPABILITIES,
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
  if (message.type === "reload") {
    reloading = true;
    const activePort = port;
    handleReloadMessage(message, activePort, () => {
      port = null;
      chrome.runtime.reload();
    });
    return;
  }
  const session = message.session || "default";
  let reply;
  if (isStopped(session)) {
    reply = { error: STOPPED };
  } else {
    // A Stop answers the in-flight call at once; the tool itself is left to finish.
    const stop = whenStopped(session);
    reply = await Promise.race([
      runTool(message.tool, message.args || {}, session),
      stop.promise.then(() => ({ error: STOPPED })),
    ]);
    stop.cancel();
  }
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
    const content = await tool(args, { session, runTool, isStopped: () => isStopped(session) });
    return { result: { content: Array.isArray(content) ? content : [text(content)] } };
  } catch (error) {
    if (error?.directCode) return { result: { content: [text(JSON.stringify({ code: error.directCode, message: error.message }))], isError: true } };
    const content = error && Array.isArray(error.content) ? error.content : [text(error && error.message ? error.message : String(error))];
    return { result: { content, isError: true } };
  }
}

function text(value) {
  return { type: "text", text: typeof value === "string" ? value : JSON.stringify(value, null, 2) };
}

/**
 * Stop the agent session owning `tabId`'s tab group. `fromPage` requests
 * (the overlay button) are refused while agent input runs on that tab, so
 * the agent cannot press Stop itself.
 */
async function stopTab(tabId, fromPage) {
  if (typeof tabId !== "number") return { ok: false, error: "No tab." };
  if (fromPage && agentInputActive(tabId)) return { ok: false, error: "The agent is acting on this tab — press Stop again" };
  let tab;
  try {
    tab = await chrome.tabs.get(tabId);
  } catch {
    return { ok: false, error: "The tab is gone." };
  }
  const session = await sessionForTab(tab);
  if (!session) return { ok: false, error: "This tab is not in a mahcode tab group." };
  if (!isSessionId(session)) return { ok: false, error: "This tab group does not belong to a mahcode session." };
  if (!port) return { ok: false, error: "Not connected to mahcode." };
  try {
    port.postMessage({ type: "stop", session });
  } catch (error) {
    return { ok: false, error: `Stop failed: ${error.message || error}` };
  }
  markStopped(session);
  const record = await sessionGroup(session);
  if (record) for (const t of await groupTabs(record)) showStopped(t.id);
  return { ok: true, session };
}

async function tabSession(tabId) {
  if (typeof tabId !== "number") return null;
  try {
    const session = await sessionForTab(await chrome.tabs.get(tabId));
    return isSessionId(session) ? session : null;
  } catch {
    return null;
  }
}

// Popup status / manual reconnect / Stop (overlay and popup).
chrome.runtime.onMessage.addListener((message, sender, sendResponse) => {
  if (sender.id !== chrome.runtime.id) return false;
  if (message && message.type === "status") {
    tabSession(message.tabId).then((session) => sendResponse({ connected: Boolean(port), error: lastError, session }));
    return true;
  } else if (message && message.type === "stop") {
    const fromPage = Boolean(sender.tab);
    stopTab(fromPage ? sender.tab.id : message.tabId, fromPage).then(sendResponse);
    return true;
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
