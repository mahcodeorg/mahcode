// Direct-client wait operations (navigation, network idle, selector).
// All functions assume the caller has already verified that `tabId` belongs to
// the session's tab group.

import { attach, inFlightCount, subscribeNetwork } from "./cdp.js";
import { whenStopped } from "./control.js";
import { fail, inventory } from "./frames.js";

function clampTimeout(ms, fallback) {
  const n = Number(ms);
  return Number.isFinite(n) && n > 0 ? Math.min(n, 120_000) : fallback;
}

/** Wait for tab navigation/load completion (optionally matching `urlPattern`). */
export async function waitNavigation(tabId, args, ctx) {
  const timeoutMs = clampTimeout(args.timeout_ms, 15_000);
  const urlPattern = typeof args.urlPattern === "string" && args.urlPattern ? args.urlPattern : null;
  const current = await chrome.tabs.get(tabId);
  if (!args.waitForNext && current.status === "complete" && (!urlPattern || (current.url || "").includes(urlPattern))) {
    return JSON.stringify({ ok: true, tabId, url: current.url || "", title: current.title || "" });
  }
  let sawLoading = !args.waitForNext && current.status === "loading";
  const stop = whenStopped(ctx.session);
  return new Promise((resolve, reject) => {
    let done = false;
    const cleanup = () => {
      done = true;
      clearTimeout(timer);
      stop.cancel();
      chrome.tabs.onUpdated.removeListener(onUpdated);
      if (chrome.webNavigation?.onCompleted) chrome.webNavigation.onCompleted.removeListener(onCompleted);
    };
    const finish = async () => {
      if (done) return;
      cleanup();
      try {
        const after = await chrome.tabs.get(tabId);
        resolve(JSON.stringify({ ok: true, tabId, url: after.url || "", title: after.title || "" }));
      } catch (error) {
        reject(fail("frame_detached", `Tab ${tabId} closed during navigation wait: ${error?.message || error}`));
      }
    };
    const onUpdated = (id, info, tab) => {
      if (done || id !== tabId) return;
      if (info.status === "loading") sawLoading = true;
      if (info.status === "complete") {
        if (args.waitForNext && !sawLoading) return;
        const url = (tab && tab.url) || info.url || "";
        if (urlPattern) {
          if (url.includes(urlPattern)) finish();
        } else if (sawLoading || info.url) {
          finish();
        }
      }
    };
    const onCompleted = (details) => {
      if (done || details.tabId !== tabId || details.frameId !== 0) return;
      if ((!args.waitForNext || sawLoading) && (!urlPattern || (details.url || "").includes(urlPattern))) finish();
    };
    const timer = setTimeout(() => {
      if (done) return;
      cleanup();
      reject(fail("timeout", `Timed out after ${timeoutMs}ms waiting for navigation on tab ${tabId}.`));
    }, timeoutMs);
    stop.promise.then(() => {
      if (done) return;
      cleanup();
      reject(new Error("stopped by user"));
    });
    chrome.tabs.onUpdated.addListener(onUpdated);
    if (chrome.webNavigation?.onCompleted) chrome.webNavigation.onCompleted.addListener(onCompleted);
  });
}

/** Wait until the tab has had zero in-flight network requests for `idle_ms`. */
export async function waitNetworkIdle(tabId, args, ctx) {
  await attach(tabId);
  const idleMs = Math.max(50, Math.min(30_000, Number(args.idle_ms) || 500));
  const timeoutMs = clampTimeout(args.timeout_ms, 15_000);
  const stop = whenStopped(ctx.session);
  return new Promise((resolve, reject) => {
    let done = false;
    let idleTimer = null;
    const cleanup = () => {
      done = true;
      clearTimeout(deadlineTimer);
      clearTimeout(idleTimer);
      stop.cancel();
      unsubscribe();
    };
    const check = () => {
      if (done) return;
      clearTimeout(idleTimer);
      idleTimer = null;
      if (inFlightCount(tabId) === 0) {
        idleTimer = setTimeout(() => {
          if (done) return;
          cleanup();
          resolve(JSON.stringify({ ok: true, tabId, idleMs }));
        }, idleMs);
      }
    };
    const unsubscribe = subscribeNetwork(tabId, check);
    const deadlineTimer = setTimeout(() => {
      if (done) return;
      cleanup();
      reject(fail("timeout", `Timed out after ${timeoutMs}ms waiting for network idle (${idleMs}ms quiet, ${inFlightCount(tabId)} in flight).`));
    }, timeoutMs);
    stop.promise.then(() => {
      if (done) return;
      cleanup();
      reject(new Error("stopped by user"));
    });
    check(); // Initial check
  });
}

/** Wait for `selector` (piercing open shadow roots) to appear in `frameId`. */
export async function waitSelector(tabId, args, ctx) {
  const timeoutMs = clampTimeout(args.timeout_ms, 10_000);
  const pollMs = Math.max(25, Math.min(1000, Number(args.poll_ms) || 100));
  const requireVisible = args.visible === true;
  const deadline = Date.now() + timeoutMs;
  let lastReason = "selector not matched";

  while (Date.now() <= deadline) {
    if (ctx.isStopped && ctx.isStopped()) throw new Error("stopped by user");
    const frames = await inventory(tabId);
    const frame = frames.find((f) => f.frameId === args.frameId);
    if (!frame || !frame.documentId) {
      lastReason = `frame ${args.frameId} not found`;
    } else if (args.expectedDocumentId && frame.documentId !== args.expectedDocumentId) {
      throw fail("frame_detached", `Frame ${args.frameId} changed while waiting for selector.`);
    } else {
      try {
        const res = await chrome.scripting.executeScript({
          target: { tabId, documentIds: [frame.documentId] },
          func: (sel, visible) => {
            function findIn(node, s) {
              if (!node || typeof node.querySelector !== "function") return null;
              const direct = node.querySelector(s);
              if (direct) return direct;
              for (const el of node.querySelectorAll("*")) {
                if (el.shadowRoot) {
                  const hit = findIn(el.shadowRoot, s);
                  if (hit) return hit;
                }
              }
              return null;
            }
            const parts = String(sel || "").split(">>>").map((p) => p.trim()).filter(Boolean);
            let cur = document;
            for (let i = 0; i < parts.length; i++) {
              const hit = findIn(cur, parts[i]);
              if (!hit) return { found: false };
              cur = i + 1 < parts.length ? (hit.shadowRoot || hit) : hit;
            }
            if (!cur || cur === document) return { found: false };
            if (visible) {
              const r = cur.getBoundingClientRect();
              const cs = getComputedStyle(cur);
              if (r.width === 0 || r.height === 0 || cs.visibility === "hidden" || cs.display === "none") {
                return { found: false, reason: "not visible" };
              }
            }
            return { found: true };
          },
          args: [args.selector, requireVisible],
        });
        const hit = res?.[0]?.result;
        if (hit && hit.found) {
          return JSON.stringify({ ok: true, tabId, frameId: args.frameId, selector: args.selector });
        }
        if (hit && hit.reason) lastReason = hit.reason;
      } catch (error) {
        lastReason = String(error?.message || error);
      }
    }
    const remaining = deadline - Date.now();
    if (remaining <= 0) break;
    await new Promise((r) => setTimeout(r, Math.min(pollMs, remaining)));
  }
  throw fail("timeout", `Timed out after ${timeoutMs}ms waiting for selector "${args.selector}" in frame ${args.frameId} (${lastReason}).`);
}
