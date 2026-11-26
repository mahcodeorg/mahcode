import { listFrames, evaluateFrame } from "./frames.js";
import { frameClick, frameSetValue, frameType, frameUpload, waitNavigation, waitNetworkIdle, waitSelector } from "./frame_actions.js";
// Browser tools (Claude-in-Chrome names and parameters).
// Each tool: async (args, ctx) => string | content[]; throw to report an error.

import "./mask.js";
import * as cdpLib from "./cdp.js";
import { pressKeys } from "./keys.js";
import { withInput } from "./control.js";
import { assertNotOverlay, markControlled, pageCall } from "./page.js";
import { createGroup, describeTabs, groupTabs, newTab, resolveTab, sessionGroup, waitForLoad } from "./tabs.js";

const { maskSensitive, maskText, maskUrl } = globalThis.__mahcodeMask;
const { cdp, consoleBuffer, insertText, mouseClick, mouseDrag, mouseMove, networkBuffer, screenshot, toCss, wheel, withDebuggerRetry } = cdpLib;

// Short names the agent uses inside browser_batch → protocol names.
const ALIASES = {
  tabs_context: "tabs_context_mcp",
  tabs_create: "tabs_create_mcp",
  tabs_close: "tabs_close_mcp",
  javascript: "javascript_tool",
  console: "read_console_messages",
  network: "read_network_requests",
  batch: "browser_batch",
};

export function resolveToolName(name) {
  const bare = String(name || "").replace(/^browser_/, "");
  return ALIASES[bare] || (TOOLS[bare] ? bare : name);
}

function image(shot) {
  return { type: "image", data: shot.data, mimeType: "image/jpeg" };
}

async function tab(args, ctx, options) {
  return resolveTab(ctx.session, args.tabId, options);
}

/** The tool's tab id, with the control overlay (and its Stop) shown. */
async function controlledTab(args, ctx) {
  const t = await tab(args, ctx);
  await markControlled(t.id);
  return t.id;
}

/** Target point for pointer actions: `ref` wins over `coordinate`. */
async function point(tabId, args) {
  if (args.ref) {
    const { x, y } = await pageCall(tabId, "refCenter", { ref: args.ref });
    return [x, y];
  }
  if (Array.isArray(args.coordinate) && args.coordinate.length === 2) return toCss(tabId, args.coordinate);
  throw new Error("Give `coordinate` [x, y] (from the latest screenshot) or `ref`.");
}

async function computer(args, ctx) {
  const t = await tab(args, ctx);
  const id = t.id;
  const modifiers = cdpLib.modifierMask(args.modifiers);
  await markControlled(id);
  switch (args.action) {
    case "screenshot": {
      const shot = await screenshot(id);
      return [{ type: "text", text: `Screenshot of tab ${id} (${shot.width}x${shot.height}; click coordinates are in these pixels).` }, image(shot)];
    }
    case "zoom": {
      if (!Array.isArray(args.region) || args.region.length !== 4) throw new Error("zoom needs region [x0, y0, x1, y1].");
      const shot = await screenshot(id, args.region);
      return [{ type: "text", text: `Zoomed region ${args.region.join(",")} of tab ${id} (${shot.width}x${shot.height}); coordinates of the full screenshot are unchanged.` }, image(shot)];
    }
    case "left_click":
    case "right_click":
    case "double_click":
    case "triple_click": {
      const at = await point(id, args);
      const button = args.action === "right_click" ? "right" : "left";
      const clickCount = { double_click: 2, triple_click: 3 }[args.action] || 1;
      await assertNotOverlay(id, at);
      await withDebuggerRetry(id, () => withInput(id, () => mouseClick(id, at, { button, clickCount, modifiers })));
      return `${args.action} at ${at.map(Math.round).join(",")} (CSS px)`;
    }
    case "hover": {
      const at = await point(id, args);
      await withDebuggerRetry(id, () => withInput(id, () => mouseMove(id, at)));
      return `Hovering at ${at.map(Math.round).join(",")}`;
    }
    case "left_click_drag": {
      if (!args.start_coordinate) throw new Error("left_click_drag needs start_coordinate and coordinate.");
      const from = toCss(id, args.start_coordinate);
      const to = toCss(id, args.coordinate);
      await assertNotOverlay(id, from);
      await assertNotOverlay(id, to);
      await withDebuggerRetry(id, () => withInput(id, () => mouseDrag(id, from, to)));
      return "Dragged";
    }
    case "type":
      if (typeof args.text !== "string") throw new Error("type needs text.");
      await withDebuggerRetry(id, () => withInput(id, () => insertText(id, args.text)));
      return `Typed ${args.text.length} characters`;
    case "key":
      if (!args.text) throw new Error("key needs text, e.g. \"Enter\" or \"cmd+a\".");
      await withDebuggerRetry(id, () => withInput(id, () => pressKeys(id, args.text, args.repeat || 1)));
      return `Pressed ${args.text}`;
    case "scroll": {
      const { width, height } = await withDebuggerRetry(id, () => cdpLib.viewport(id));
      const at = args.coordinate ? toCss(id, args.coordinate) : [width / 2, height / 2];
      const ticks = (args.scroll_amount || 3) * 100;
      const dir = args.scroll_direction || "down";
      const dx = dir === "left" ? -ticks : dir === "right" ? ticks : 0;
      const dy = dir === "up" ? -ticks : dir === "down" ? ticks : 0;
      await withDebuggerRetry(id, () => withInput(id, () => wheel(id, at, dx, dy)));
      await new Promise((r) => setTimeout(r, 300));
      return `Scrolled ${dir}`;
    }
    case "scroll_to":
      if (!args.ref) throw new Error("scroll_to needs ref.");
      await pageCall(id, "refCenter", { ref: args.ref });
      return `Scrolled ${args.ref} into view`;
    case "wait": {
      const seconds = Math.max(0, Math.min(10, Number(args.duration) || 1));
      await new Promise((r) => setTimeout(r, seconds * 1000));
      return `Waited ${seconds}s`;
    }
    default:
      throw new Error(`Unknown computer action "${args.action}".`);
  }
}

async function navigate(args, ctx) {
  const t = await tab(args, ctx, { create: true });
  // Attach first so console and network are recorded from the first request.
  await cdpLib.attach(t.id).catch(() => {});
  const loaded = waitForLoad(t.id, { checkNow: false });
  if (args.url === "back") await chrome.tabs.goBack(t.id);
  else if (args.url === "forward") await chrome.tabs.goForward(t.id);
  else {
    let url = String(args.url || "").trim();
    if (!url) throw new Error("navigate needs url.");
    if (!/^[a-z][a-z0-9+.-]*:/i.test(url)) url = `https://${url}`;
    await chrome.tabs.update(t.id, { url });
  }
  await loaded;
  await markControlled(t.id);
  const after = await chrome.tabs.get(t.id);
  return `Tab ${t.id}: ${after.title || "(untitled)"} — ${after.url}`;
}

async function tabsContext(args, ctx) {
  let record = await sessionGroup(ctx.session);
  if (!record) {
    if (!args.createIfEmpty) return "No tab group for this session yet. Call again with createIfEmpty: true to open one.";
    record = await createGroup(ctx.session);
  }
  return describeTabs(await groupTabs(record), record.activeTabId);
}

async function javascriptTool(args, ctx) {
  const t = await tab(args, ctx);
  const result = await cdp(t.id, "Runtime.evaluate", {
    expression: String(args.text || ""),
    replMode: true,
    awaitPromise: true,
    returnByValue: true,
    userGesture: true,
    timeout: 30000,
  });
  if (result.exceptionDetails) {
    const d = result.exceptionDetails;
    throw new Error((d.exception && d.exception.description) || d.text);
  }
  const value = result.result;
  if (value.type === "undefined") return "undefined";
  if (!("value" in value)) return maskText(value.description || value.type);
  const masked = maskSensitive(value.value);
  return typeof masked === "string" ? masked : JSON.stringify(masked, null, 2) ?? String(masked);
}

async function readConsole(args, ctx) {
  const t = await tab(args, ctx);
  await cdpLib.attach(t.id);
  let entries = consoleBuffer(t.id);
  if (args.onlyErrors) entries = entries.filter((e) => e.level === "error" || e.level === "assert");
  if (args.pattern) entries = entries.filter((e) => e.text.includes(args.pattern));
  const out = entries.slice(-(args.limit || 50)).map((e) => `[${e.level}] ${maskText(e.text)}`);
  if (args.clear) consoleBuffer(t.id).length = 0;
  return out.length ? out.join("\n") : "No console messages (recording starts when mahcode first touches the tab).";
}

async function readNetwork(args, ctx) {
  const t = await tab(args, ctx);
  await cdpLib.attach(t.id);
  if (args.requestId) {
    const body = await cdp(t.id, "Network.getResponseBody", { requestId: args.requestId });
    const text = body.base64Encoded ? `[base64, ${body.body.length} chars]` : maskText(body.body);
    return text.length > 50000 ? `${text.slice(0, 50000)}\n… truncated` : text;
  }
  let entries = Array.from(networkBuffer(t.id).values());
  if (args.urlPattern) entries = entries.filter((e) => e.url.includes(args.urlPattern));
  const out = entries.slice(-(args.limit || 50)).map((e) => {
    const url = maskUrl(e.url);
    return `${e.requestId} ${e.method} ${e.status ?? "pending"} ${e.type} ${url.length > 200 ? `${url.slice(0, 200)}…` : url}`;
  });
  if (args.clear) networkBuffer(t.id).clear();
  return out.length ? out.join("\n") : "No requests recorded (recording starts when mahcode first touches the tab).";
}

async function fileUpload(args, ctx) {
  const t = await tab(args, ctx);
  const token = `u${Date.now()}${Math.random().toString(36).slice(2)}`;
  await pageCall(t.id, "markForUpload", { ref: args.ref, token });
  const { root } = await cdp(t.id, "DOM.getDocument", { depth: -1, pierce: true });
  const { nodeId } = await cdp(t.id, "DOM.querySelector", { nodeId: root.nodeId, selector: `[data-mahcode-upload="${token}"]` });
  if (!nodeId) throw new Error(`${args.ref} could not be located for upload.`);
  await cdp(t.id, "DOM.setFileInputFiles", { files: args.paths, nodeId });
  return `Attached ${args.paths.length} file(s) to ${args.ref}`;
}

async function batch(args, ctx) {
  const content = [];
  const actions = Array.isArray(args.actions) ? args.actions : [];
  for (let i = 0; i < actions.length; i++) {
    if (ctx.isStopped && ctx.isStopped()) throw new Error(`stopped by user (before step ${i + 1} of ${actions.length})`);
    const { name, input } = actions[i] || {};
    const reply = await ctx.runTool(name, input || {}, ctx.session);
    const items = reply.error ? [{ type: "text", text: reply.error }] : reply.result.content;
    content.push({ type: "text", text: `[${i + 1}] ${name}:` }, ...items);
    if (reply.error || reply.result.isError) {
      content.push({ type: "text", text: `Stopped at step ${i + 1} of ${actions.length}.` });
      throw Object.assign(new Error(content.filter((c) => c.type === "text").map((c) => c.text).join("\n")), { content });
    }
  }
  return content.length ? content : "No actions given.";
}

export const TOOLS = {
  direct_list_frames: async (args, ctx) => JSON.stringify(await listFrames((await tab(args, ctx)).id)),
  direct_evaluate_frame: async (args, ctx) => evaluateFrame((await tab(args, ctx)).id, args),
  direct_frame_click: async (args, ctx) => frameClick((await tab(args, ctx)).id, args),
  direct_frame_type: async (args, ctx) => frameType((await tab(args, ctx)).id, args),
  direct_frame_set_value: async (args, ctx) => frameSetValue((await tab(args, ctx)).id, args),
  direct_frame_upload: async (args, ctx) => frameUpload((await tab(args, ctx)).id, args),
  direct_wait_navigation: async (args, ctx) => waitNavigation((await tab(args, ctx)).id, args, ctx),
  direct_wait_network_idle: async (args, ctx) => waitNetworkIdle((await tab(args, ctx)).id, args, ctx),
  direct_wait_selector: async (args, ctx) => waitSelector((await tab(args, ctx)).id, args, ctx),
  ping: async () => `mahcode extension ${chrome.runtime.getManifest().version}`,
  // Where the tool's tab is; the daemon checks it against [browser] domains.
  tab_url: async (args, ctx) => {
    const t = await tab(args, ctx);
    return JSON.stringify({ tabId: t.id, url: t.url || "", pendingUrl: t.pendingUrl || "" });
  },
  tabs_context_mcp: tabsContext,
  tabs_create_mcp: async (args, ctx) => {
    const t = await newTab(ctx.session, args.active !== false);
    return `Opened tab ${t.id}`;
  },
  tabs_close_mcp: async (args, ctx) => {
    const t = await tab(args, ctx);
    await chrome.tabs.remove(t.id);
    return `Closed tab ${t.id}`;
  },
  navigate,
  computer,
  read_page: async (args, ctx) => pageCall(await controlledTab(args, ctx), "readPage", args),
  find: async (args, ctx) => pageCall(await controlledTab(args, ctx), "find", args),
  form_input: async (args, ctx) => pageCall(await controlledTab(args, ctx), "formInput", args),
  get_page_text: async (args, ctx) => maskText(await pageCall(await controlledTab(args, ctx), "pageText", args)),
  javascript_tool: javascriptTool,
  read_console_messages: readConsole,
  read_network_requests: readNetwork,
  resize_window: async (args, ctx) => {
    const t = await tab(args, ctx);
    await chrome.windows.update(t.windowId, { width: Math.round(args.width), height: Math.round(args.height), state: "normal" });
    return `Resized window to ${args.width}x${args.height}`;
  },
  file_upload: fileUpload,
  browser_batch: batch,
};
