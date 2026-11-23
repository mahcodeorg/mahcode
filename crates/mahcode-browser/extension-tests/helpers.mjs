// Test helpers: load the classic page scripts into a jsdom window and stub
// the small chrome.* surface the modules under test touch.

import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { JSDOM } from "jsdom";

const ext = (path) => fileURLToPath(new URL(`../extension/${path}`, import.meta.url));
const MASK_JS = readFileSync(ext("lib/mask.js"), "utf8");
const AGENT_JS = readFileSync(ext("content/agent.js"), "utf8");

export const RECT = { top: 10, left: 10, bottom: 30, right: 110, width: 100, height: 20, x: 10, y: 10 };
const OFFSCREEN = { ...RECT, top: 5000, bottom: 5020, y: 5000 };

// jsdom has no layout: every rendered element gets one client rect,
// `data-offscreen` moves it below the viewport,
// innerText falls back to textContent, and computed opacity defaults to "1"
// (jsdom leaves it "", which a browser never reports).
export function fakeLayout(win) {
  const computed = win.getComputedStyle.bind(win);
  win.getComputedStyle = (el, pseudo) => {
    const style = computed(el, pseudo);
    return new Proxy(style, {
      get: (target, key) => (key === "opacity" ? target.opacity || "1" : Reflect.get(target, key, target)),
    });
  };
  const proto = win.Element.prototype;
  // Like a browser, nothing under a display:none ancestor has a box.
  proto.getClientRects = function () {
    for (let el = this; el; el = el.parentElement || (el.getRootNode().host ?? null)) {
      if (el.ownerDocument.defaultView.getComputedStyle(el).display === "none") return [];
    }
    return [this.getBoundingClientRect()];
  };
  proto.getBoundingClientRect = function () {
    return this.hasAttribute("data-offscreen") ? OFFSCREEN : RECT;
  };
  proto.scrollIntoView = function () {};
  Object.defineProperty(win.HTMLElement.prototype, "innerText", {
    configurable: true,
    get() {
      return this.textContent;
    },
  });
}

/**
 * A page with mask.js + content/agent.js injected. Returns
 * { dom, window, document, agent, shadowRoots, sent, reinject } where `shadowRoots`
 * records every attachShadow (closed ones too) and `sent` every
 * chrome.runtime.sendMessage.
 */
export function loadPage(html, { url = "https://example.test/page" } = {}) {
  const dom = new JSDOM(html, { runScripts: "outside-only", url, pretendToBeVisual: true });
  const { window } = dom;
  fakeLayout(window);
  const shadowRoots = [];
  const attach = window.Element.prototype.attachShadow;
  window.Element.prototype.attachShadow = function (init) {
    const root = attach.call(this, init);
    shadowRoots.push(root);
    return root;
  };
  const sent = [];
  window.chrome = { runtime: { sendMessage: (msg, cb) => { sent.push(msg); cb && cb({ ok: true }); }, lastError: undefined } };
  const reinject = () => {
    window.eval(MASK_JS);
    window.eval(AGENT_JS);
  };
  reinject();
  return { dom, window, document: window.document, agent: window.__mahcode, shadowRoots, sent, reinject };
}

/** Every `[ref_N]` with its line, in order. */
export function refsOf(text) {
  return [...text.matchAll(/^.*\[(ref_\d+)\].*$/gm)].map((m) => ({ ref: m[1], line: m[0] }));
}

/** The ref on the first line matching `pattern`. */
export function refOn(text, pattern) {
  const hit = refsOf(text).find(({ line }) => pattern.test(line));
  if (!hit) throw new Error(`no ref line matches ${pattern} in:\n${text}`);
  return hit.ref;
}

/** In-memory chrome.storage.session + chrome.tabGroups for lib/tabs.js. */
export function stubChrome({ groups = {}, liveGroups = [] } = {}) {
  const store = { "mahcode-groups": groups };
  globalThis.chrome = {
    storage: {
      session: {
        get: async (key) => (key in store ? { [key]: structuredClone(store[key]) } : {}),
        set: async (items) => Object.assign(store, structuredClone(items)),
      },
    },
    tabGroups: {
      get: async (id) => {
        if (!liveGroups.includes(id)) throw new Error(`No group with id: ${id}`);
        return { id };
      },
    },
  };
  return store;
}
