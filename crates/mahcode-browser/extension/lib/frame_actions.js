// Direct-client frame-aware input, file upload, and wait operations.
// All functions assume the caller has already verified that `tabId` belongs to
// the session's tab group.

import { attach, cdp, inFlightCount, insertText, modifierMask, mouseClick, sendSession, subscribeNetwork, withAwakeTab } from "./cdp.js";
import { whenStopped } from "./control.js";
import { fail, inventory, resolveFrame, withFrameCdpTarget } from "./frames.js";
import { pressKeys } from "./keys.js";
import { overlayHit } from "./page.js";
import { withInput } from "./control.js";

/**
 * Self-contained DOM query helper serialized into `executeScript` / CDP eval.
 * Supports plain CSS selectors (walking open shadow roots in tree order) and
 * explicit `>>>` shadow-piercing chains (e.g. `my-host >>> input[name=q]`).
 */
const QUERY_DEEP_SOURCE = `(function queryDeep(root, selector) {
  function findIn(node, sel) {
    if (!node || typeof node.querySelector !== "function") return null;
    try {
      const direct = node.querySelector(sel);
      if (direct) return direct;
    } catch (e) {
      throw new Error("Invalid selector: " + (e && e.message ? e.message : sel));
    }
    const all = node.querySelectorAll("*");
    for (const el of all) {
      if (el.shadowRoot) {
        const found = findIn(el.shadowRoot, sel);
        if (found) return found;
      }
    }
    return null;
  }
  const parts = String(selector || "").split(">>>").map((s) => s.trim()).filter(Boolean);
  if (!parts.length) return null;
  let current = root;
  for (let i = 0; i < parts.length; i++) {
    const found = findIn(current, parts[i]);
    if (!found) return null;
    current = i + 1 < parts.length ? (found.shadowRoot || found) : found;
  }
  return current;
})`;

/** Walk ancestor frames from root down to `frame` so we can sum viewport offsets. */
function ancestorChain(frames, frame) {
  const byId = new Map(frames.map((f) => [f.frameId, f]));
  const chain = [];
  let cur = frame;
  const seen = new Set();
  while (cur && !seen.has(cur.frameId)) {
    seen.add(cur.frameId);
    chain.push(cur);
    if (cur.frameId === 0 || cur.parentFrameId < 0) break;
    cur = byId.get(cur.parentFrameId);
  }
  chain.reverse(); // [root, ..., frame]
  return chain;
}

/** Content-box offset of `childFrame` inside `parentFrame` (CSS px). */
async function childFrameOffset(tabId, parentFrame, childFrame) {
  // First try DOM-level iframe lookup in parentFrame (pierces open shadow roots,
  // scrolls the iframe into view so the target is reachable in the top viewport).
  const res = await chrome.scripting.executeScript({
    target: { tabId, documentIds: [parentFrame.documentId] },
    func: (childUrl) => {
      function collectIframes(root, out) {
        if (!root || typeof root.querySelectorAll !== "function") return;
        for (const el of root.querySelectorAll("iframe, frame")) out.push(el);
        for (const el of root.querySelectorAll("*")) {
          if (el.shadowRoot) collectIframes(el.shadowRoot, out);
        }
      }
      const iframes = [];
      collectIframes(document, iframes);
      const match =
        iframes.find((f) => f.src === childUrl) ||
        iframes.find((f) => {
          try { return f.contentWindow && f.contentWindow.location && f.contentWindow.location.href === childUrl; } catch { return false; }
        }) ||
        (iframes.length === 1 ? iframes[0] : null);
      if (!match) return null;
      match.scrollIntoView({ block: "center", inline: "center", behavior: "instant" });
      const rect = match.getBoundingClientRect();
      const cs = getComputedStyle(match);
      return {
        x: rect.left + (parseFloat(cs.borderLeftWidth) || 0) + (parseFloat(cs.paddingLeft) || 0),
        y: rect.top + (parseFloat(cs.borderTopWidth) || 0) + (parseFloat(cs.paddingTop) || 0),
      };
    },
    args: [childFrame.url || ""],
  });
  const domOffset = res?.[0]?.result;
  if (domOffset) return domOffset;

  // Fallback for iframes whose src attribute was rewritten or omitted: ask CDP DOM.getFrameOwner.
  try {
    await attach(tabId);
    const { frameTree } = await cdp(tabId, "Page.getFrameTree");
    const stack = [frameTree];
    let cdpChildId = null;
    while (stack.length) {
      const node = stack.pop();
      if (node.frame && node.frame.url === childFrame.url && node.frame.parentId) {
        cdpChildId = node.frame.id;
        break;
      }
      for (const c of node.childFrames || []) stack.push(c);
    }
    if (cdpChildId) {
      const { backendNodeId } = await cdp(tabId, "DOM.getFrameOwner", { frameId: cdpChildId });
      const { model } = await cdp(tabId, "DOM.getBoxModel", { backendNodeId });
      if (model && Array.isArray(model.content) && model.content.length >= 2) {
        return { x: model.content[0], y: model.content[1] };
      }
    }
  } catch {}

  throw fail("frame_detached", `Could not locate iframe offset for frame ${childFrame.frameId} in parent frame ${parentFrame.frameId}.`);
}

/** Locate `selector` inside `frameId`, scroll into view, return tab viewport center `[x, y]`. */
export async function locateInFrame(tabId, frameId, selector, expectedDocumentId) {
  const { frame, frames } = await resolveFrame(tabId, frameId, expectedDocumentId);
  const chain = ancestorChain(frames, frame);
  let offsetX = 0;
  let offsetY = 0;
  for (let i = 0; i < chain.length - 1; i++) {
    const delta = await childFrameOffset(tabId, chain[i], chain[i + 1]);
    offsetX += delta.x;
    offsetY += delta.y;
  }

  let results;
  try {
    results = await chrome.scripting.executeScript({
      target: { tabId, documentIds: [frame.documentId] },
      func: (sel) => {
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
        try {
          const parts = String(sel || "").split(">>>").map((p) => p.trim()).filter(Boolean);
          let cur = document;
          for (let i = 0; i < parts.length; i++) {
            const hit = findIn(cur, parts[i]);
            if (!hit) return { notFound: true };
            cur = i + 1 < parts.length ? (hit.shadowRoot || hit) : hit;
          }
          if (!cur || cur === document) return { notFound: true };
          if (typeof cur.scrollIntoView === "function") {
            cur.scrollIntoView({ block: "center", inline: "center", behavior: "instant" });
          }
          const r = cur.getBoundingClientRect();
          if (r.width === 0 && r.height === 0) return { notVisible: true };
          return { x: r.left + r.width / 2, y: r.top + r.height / 2, width: r.width, height: r.height };
        } catch (error) {
          return { error: String(error?.message || error) };
        }
      },
      args: [selector],
    });
  } catch (error) {
    throw fail("frame_detached", `Frame ${frameId} detached while locating selector: ${error?.message || error}`);
  }
  const hit = results?.[0]?.result;
  if (!hit || hit.notFound) throw fail("element_not_found", `Selector "${selector}" not found in frame ${frameId}.`);
  if (hit.error) throw fail("eval_error", hit.error);
  if (hit.notVisible) throw fail("element_not_visible", `Selector "${selector}" has zero size in frame ${frameId}.`);
  return { x: offsetX + hit.x, y: offsetY + hit.y, width: hit.width, height: hit.height, frame };
}

async function frameDocumentChanged(tabId, frameId, originalDocId) {
  try {
    const frames = await inventory(tabId);
    const cur = frames.find((f) => f.frameId === frameId);
    if (!cur || cur.documentId !== originalDocId) return true;
  } catch {}
  try {
    const t = await chrome.tabs.get(tabId);
    if (t && t.status === "loading") return true;
  } catch {}
  return false;
}

/** Pick an element point inside `hit` that is not covered by the Stop overlay. */
async function pickUncoveredPoint(tabId, hit) {
  const points = [[hit.x, hit.y]];
  const halfWidth = Math.max(0, hit.width / 2 - Math.min(1, hit.width / 4));
  const halfHeight = Math.max(0, hit.height / 2 - Math.min(1, hit.height / 4));
  for (const dx of [-halfWidth, halfWidth]) {
    for (const dy of [-halfHeight, halfHeight]) {
      points.push([hit.x + dx, hit.y + dy]);
    }
  }
  for (const candidate of points) {
    if (!(await overlayHit(tabId, candidate))) return candidate;
  }
  throw fail("occluded_by_stop_control", "No tested point on the element is clear of the Stop control.");
}

async function execInFrame(tabId, documentId, func, args, world = "MAIN") {
  const results = await chrome.scripting.executeScript({
    target: { tabId, documentIds: [documentId] },
    world,
    func,
    args,
  });
  return results?.[0]?.result;
}

/**
 * Real CDP mouse click on an element inside `frameId` (piercing open shadow roots).
 * Wakes inactive tabs via `withAwakeTab` without activating them, verifies that
 * a trusted click arrived via a one-shot capture listener, and falls back to
 * `element.click()` (or native `<select>` option selection) if no trusted event
 * arrives within ~500 ms. Throws `input_not_delivered` if neither path delivers.
 */
export async function frameClick(tabId, args) {
  const hit = await locateInFrame(tabId, args.frameId, args.selector, args.expectedDocumentId);
  const [x, y] = await pickUncoveredPoint(tabId, hit);
  const button = args.button || "left";
  const clickCount = Number.isInteger(args.clickCount) && args.clickCount > 0 ? args.clickCount : 1;
  const modifiers = modifierMask(args.modifiers);
  const eventType = button === "right" ? "contextmenu" : button === "middle" ? "auxclick" : "click";
  const verifyMs = Number.isFinite(Number(args.verify_ms)) ? Math.max(20, Math.min(2000, Number(args.verify_ms))) : 500;
  const token = `c${Date.now()}_${Math.random().toString(36).slice(2)}`;
  const docId = hit.frame.documentId;

  // Arm one-shot capture listener on the target element before dispatching CDP input.
  await execInFrame(
    tabId,
    docId,
    (sel, tok, evType) => {
      function findIn(node, s) {
        if (!node || typeof node.querySelector !== "function") return null;
        const direct = node.querySelector(s);
        if (direct) return direct;
        for (const el of node.querySelectorAll("*")) {
          if (el.shadowRoot) {
            const found = findIn(el.shadowRoot, s);
            if (found) return found;
          }
        }
        return null;
      }
      const parts = String(sel || "").split(">>>").map((p) => p.trim()).filter(Boolean);
      let cur = document;
      for (let i = 0; i < parts.length; i++) {
        const found = findIn(cur, parts[i]);
        if (!found) return { notFound: true };
        cur = i + 1 < parts.length ? (found.shadowRoot || found) : found;
      }
      if (!cur || cur === document) return { notFound: true };
      const store = (globalThis.__mahcodeClickProbes = globalThis.__mahcodeClickProbes || {});
      const state = { fired: false, trusted: false, navigated: false, el: cur, evType };
      const onEvent = (e) => {
        state.fired = true;
        if (e && e.isTrusted) state.trusted = true;
      };
      const onNav = () => { state.navigated = true; };
      state.cleanup = () => {
        cur.removeEventListener(evType, onEvent, true);
        if (typeof window !== "undefined" && window.removeEventListener) {
          window.removeEventListener("pagehide", onNav);
          window.removeEventListener("beforeunload", onNav);
        }
      };
      cur.addEventListener(evType, onEvent, { capture: true, once: true });
      if (typeof window !== "undefined" && window.addEventListener) {
        window.addEventListener("pagehide", onNav, { once: true });
        window.addEventListener("beforeunload", onNav, { once: true });
      }
      store[tok] = state;
      return { armed: true };
    },
    [args.selector, token, eventType],
  );

  await withAwakeTab(tabId, () =>
    withInput(tabId, () => mouseClick(tabId, [x, y], { button, clickCount, modifiers })),
  );

  // Poll up to verifyMs for trusted event delivery (or frame navigation).
  const deadline = Date.now() + verifyMs;
  let deliveredInput = false;
  while (true) {
    try {
      const state = await execInFrame(
        tabId,
        docId,
        (tok) => {
          const s = globalThis.__mahcodeClickProbes?.[tok];
          return s ? { fired: s.fired, trusted: s.trusted, navigated: s.navigated } : null;
        },
        [token],
      );
      if (state && (state.trusted || state.navigated)) {
        deliveredInput = true;
        break;
      }
    } catch {
      if (await frameDocumentChanged(tabId, args.frameId, docId)) {
        deliveredInput = true;
        break;
      }
    }
    if (Date.now() >= deadline) break;
    await new Promise((r) => setTimeout(r, Math.min(25, Math.max(1, deadline - Date.now()))));
  }

  if (deliveredInput) {
    await execInFrame(
      tabId,
      docId,
      (tok) => {
        const s = globalThis.__mahcodeClickProbes?.[tok];
        if (s) {
          s.cleanup?.();
          delete globalThis.__mahcodeClickProbes[tok];
        }
      },
      [token],
    ).catch(() => {});
    return JSON.stringify({ ok: true, frameId: args.frameId, x: Math.round(x), y: Math.round(y), delivered: "input" });
  }

  // Fallback to DOM click (left button only): handles hidden-tab input drops and <option> clicks.
  if (button === "left") {
    let fallback = null;
    try {
      fallback = await execInFrame(
        tabId,
        docId,
        (tok) => {
          const store = globalThis.__mahcodeClickProbes || {};
          const s = store[tok];
          if (!s) return { error: "probe lost" };
          s.cleanup?.();
          delete store[tok];
          const el = s.el;
          if (!el || !el.isConnected) return { delivered: false, reason: "element detached" };
          if (el.disabled) return { delivered: false, reason: "element is disabled" };
          const tag = (el.tagName || "").toLowerCase();
          if (tag === "option") {
            const select = el.closest ? el.closest("select") : el.parentElement;
            if (select && (select.tagName || "").toLowerCase() === "select") {
              if (select.disabled) return { delivered: false, reason: "select is disabled" };
              const prev = select.value;
              el.selected = true;
              const setter = Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, "value")?.set;
              if (setter) setter.call(select, el.value);
              else select.value = el.value;
              if (select._valueTracker && typeof select._valueTracker.setValue === "function") {
                select._valueTracker.setValue(prev);
              }
              select.dispatchEvent(new Event("input", { bubbles: true, composed: true }));
              select.dispatchEvent(new Event("change", { bubbles: true, composed: true }));
              return { delivered: select.value === el.value || el.selected === true };
            }
          }
          let domFired = false;
          const onDomClick = () => { domFired = true; };
          el.addEventListener("click", onDomClick, { capture: true, once: true });
          if (typeof el.focus === "function") el.focus();
          if (typeof el.click === "function") el.click();
          el.removeEventListener("click", onDomClick, true);
          return { delivered: domFired };
        },
        [token],
      );
    } catch {
      if (await frameDocumentChanged(tabId, args.frameId, docId)) {
        fallback = { delivered: true };
      }
    }
    if (fallback?.delivered) {
      return JSON.stringify({ ok: true, frameId: args.frameId, x: Math.round(x), y: Math.round(y), delivered: "dom_click" });
    }
    throw fail(
      "input_not_delivered",
      `Click on "${args.selector}" in frame ${args.frameId} was not delivered (${fallback?.reason || "neither CDP input nor DOM click fired"}).`,
    );
  }

  await execInFrame(
    tabId,
    docId,
    (tok) => {
      const s = globalThis.__mahcodeClickProbes?.[tok];
      if (s) {
        s.cleanup?.();
        delete globalThis.__mahcodeClickProbes[tok];
      }
    },
    [token],
  ).catch(() => {});
  throw fail(
    "input_not_delivered",
    `Mouse ${button} click on "${args.selector}" in frame ${args.frameId} did not deliver a trusted ${eventType} event within ${verifyMs}ms.`,
  );
}

/**
 * Real CDP text insertion (`Input.insertText`) and/or key events (`Enter`, `Tab`, `ArrowDown`, ...).
 * Wakes inactive tabs via `withAwakeTab`, verifies delivery on the target element,
 * falls back to native prototype setter + `input`/`change` events if `insertText`
 * did not update the element, and throws `input_not_delivered` if nothing changed.
 */
export async function frameType(tabId, args) {
  const hasText = typeof args.text === "string" && args.text.length > 0;
  const keysList = Array.isArray(args.keys)
    ? args.keys.map(String).filter(Boolean)
    : typeof args.keys === "string" && args.keys.trim()
      ? [args.keys.trim()]
      : [];
  if (!hasText && keysList.length === 0) {
    throw fail("eval_error", "frame_type requires non-empty `text` or `keys`.");
  }

  const { frame } = await resolveFrame(tabId, args.frameId, args.expectedDocumentId);
  const docId = frame.documentId;
  const token = `t${Date.now()}_${Math.random().toString(36).slice(2)}`;

  // Snapshot target value and arm keydown/input probe before dispatching CDP input.
  const armed = await execInFrame(
    tabId,
    docId,
    (sel, tok) => {
      function findIn(node, s) {
        if (!node || typeof node.querySelector !== "function") return null;
        const direct = node.querySelector(s);
        if (direct) return direct;
        for (const el of node.querySelectorAll("*")) {
          if (el.shadowRoot) {
            const found = findIn(el.shadowRoot, s);
            if (found) return found;
          }
        }
        return null;
      }
      let cur = null;
      if (sel) {
        const parts = String(sel).split(">>>").map((p) => p.trim()).filter(Boolean);
        cur = document;
        for (let i = 0; i < parts.length; i++) {
          const found = findIn(cur, parts[i]);
          if (!found) return { notFound: true };
          cur = i + 1 < parts.length ? (found.shadowRoot || found) : found;
        }
        if (cur === document) return { notFound: true };
      } else {
        cur = document.activeElement;
      }
      if (!cur) return { noTarget: true };
      const readVal = (el) => {
        const tag = (el.tagName || "").toLowerCase();
        if (tag === "input" || tag === "textarea" || tag === "select") return String(el.value ?? "");
        if (el.isContentEditable) return String(el.textContent ?? "");
        return null;
      };
      const store = (globalThis.__mahcodeTypeProbes = globalThis.__mahcodeTypeProbes || {});
      const state = {
        el: cur,
        before: readVal(cur),
        keyEvents: 0,
        trustedKeyEvents: 0,
        inputEvents: 0,
      };
      const onKey = (e) => {
        state.keyEvents += 1;
        if (e && e.isTrusted) state.trustedKeyEvents += 1;
      };
      const onInput = () => { state.inputEvents += 1; };
      state.cleanup = () => {
        cur.removeEventListener("keydown", onKey, true);
        cur.removeEventListener("input", onInput, true);
      };
      cur.addEventListener("keydown", onKey, true);
      cur.addEventListener("input", onInput, true);
      store[tok] = state;
      return { armed: true, before: state.before, editable: state.before !== null };
    },
    [args.selector || null, token],
  ).catch(() => null);

  if (armed?.notFound) {
    throw fail("element_not_found", `Selector "${args.selector}" not found in frame ${args.frameId}.`);
  }

  let delivered = "input";
  await withAwakeTab(tabId, async () => {
    if (args.selector) {
      const hit = await locateInFrame(tabId, args.frameId, args.selector, args.expectedDocumentId);
      const [x, y] = await pickUncoveredPoint(tabId, hit);
      await withInput(tabId, () => mouseClick(tabId, [x, y]));
      // Ensure DOM focus is on the target element even in an inactive tab.
      await execInFrame(
        tabId,
        docId,
        (tok) => {
          const el = globalThis.__mahcodeTypeProbes?.[tok]?.el;
          if (el && typeof el.focus === "function" && document.activeElement !== el) el.focus();
        },
        [token],
      ).catch(() => {});
    }
    if (args.clear) {
      const selectAll = typeof navigator !== "undefined" && /Mac/i.test(navigator.platform || "") ? "cmd+a" : "ctrl+a";
      await withInput(tabId, () => pressKeys(tabId, `${selectAll} Backspace`));
    }
    if (hasText) {
      await withInput(tabId, () => insertText(tabId, args.text));
    }
    for (const chordSeq of keysList) {
      await withInput(tabId, () => pressKeys(tabId, chordSeq));
    }
  });

  // Verify delivery on the probed target (skip only when no DOM target existed, e.g. bare page-level keys).
  if (armed?.armed) {
    let check = null;
    try {
      check = await execInFrame(
        tabId,
        docId,
        (tok, wantedText, clearFlag, wantedKeys) => {
          const store = globalThis.__mahcodeTypeProbes || {};
          const s = store[tok];
          if (!s) return { ok: true, delivered: "input" };
          s.cleanup?.();
          delete store[tok];
          const el = s.el;
          if (!el || !el.isConnected) return { ok: true, delivered: "input" };
          const tag = (el.tagName || "").toLowerCase();
          const readVal = () => {
            if (tag === "input" || tag === "textarea" || tag === "select") return String(el.value ?? "");
            if (el.isContentEditable) return String(el.textContent ?? "");
            return null;
          };
          const after = readVal();
          const textNeeded = typeof wantedText === "string" && wantedText.length > 0;
          const textDelivered =
            !textNeeded ||
            after === null ||
            (clearFlag ? after === wantedText : (after !== s.before || after.includes(wantedText)));
          const keysNeeded = Array.isArray(wantedKeys) && wantedKeys.length > 0;
          const keysDelivered = !keysNeeded || s.keyEvents > 0 || after !== s.before;

          if (textDelivered && keysDelivered) {
            return { ok: true, delivered: "input" };
          }

          // Fallback: set value via native prototype setter + input/change events, and dispatch key events if needed.
          if (el.disabled || el.readOnly) {
            return { ok: false, reason: el.disabled ? "element is disabled" : "element is readonly" };
          }
          let usedFallback = null;
          if (textNeeded && !textDelivered && after !== null) {
            const targetVal = clearFlag ? wantedText : `${s.before || ""}${wantedText}`;
            if (typeof el.focus === "function") el.focus();
            if (tag === "input" || tag === "textarea") {
              const proto = tag === "textarea" ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
              const setter = Object.getOwnPropertyDescriptor(proto, "value")?.set;
              if (setter) setter.call(el, targetVal);
              else el.value = targetVal;
              if (el._valueTracker && typeof el._valueTracker.setValue === "function") {
                el._valueTracker.setValue(s.before || "");
              }
            } else if (el.isContentEditable) {
              el.textContent = targetVal;
            }
            el.dispatchEvent(new Event("input", { bubbles: true, composed: true }));
            el.dispatchEvent(new Event("change", { bubbles: true, composed: true }));
            const verified = readVal();
            if (verified !== targetVal && verified === s.before) {
              return { ok: false, reason: "value did not update after DOM setter fallback" };
            }
            usedFallback = "dom_set_value";
          }
          if (keysNeeded && !keysDelivered) {
            for (const seq of wantedKeys) {
              for (const key of String(seq).trim().split(/\s+/).filter(Boolean)) {
                el.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true, composed: true }));
                el.dispatchEvent(new KeyboardEvent("keyup", { key, bubbles: true, cancelable: true, composed: true }));
              }
            }
            usedFallback = usedFallback || "dom_keys";
          }
          return usedFallback
            ? { ok: true, delivered: usedFallback }
            : { ok: false, reason: "input was not delivered to target element" };
        },
        [token, hasText ? args.text : "", Boolean(args.clear), keysList],
      );
    } catch {
      if (await frameDocumentChanged(tabId, args.frameId, docId)) {
        check = { ok: true, delivered: "input" };
      }
    }
    if (check && !check.ok) {
      throw fail("input_not_delivered", `Typing in frame ${args.frameId} was not delivered (${check.reason || "value unchanged"}).`);
    }
    if (check?.delivered) delivered = check.delivered;
  }

  return JSON.stringify({ ok: true, typed: hasText ? args.text.length : 0, keys: keysList, delivered });
}

/** Cheap React-compatible value setter inside a frame (native prototype setter + input/change events). */
export async function frameSetValue(tabId, args) {
  const { frame } = await resolveFrame(tabId, args.frameId, args.expectedDocumentId);
  let results;
  try {
    results = await chrome.scripting.executeScript({
      target: { tabId, documentIds: [frame.documentId] },
      world: "MAIN",
      func: (sel, value) => {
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
        try {
          const parts = String(sel || "").split(">>>").map((p) => p.trim()).filter(Boolean);
          let cur = document;
          for (let i = 0; i < parts.length; i++) {
            const hit = findIn(cur, parts[i]);
            if (!hit) return { notFound: true };
            cur = i + 1 < parts.length ? (hit.shadowRoot || hit) : hit;
          }
          if (!cur || cur === document) return { notFound: true };
          if (cur.disabled || cur.readOnly) {
            return { notDelivered: cur.disabled ? "Element is disabled." : "Element is readonly." };
          }
          const tag = (cur.tagName || "").toLowerCase();
          const type = (cur.type || "").toLowerCase();
          if (typeof cur.focus === "function") cur.focus();
          const fire = () => {
            cur.dispatchEvent(new Event("input", { bubbles: true, composed: true }));
            cur.dispatchEvent(new Event("change", { bubbles: true, composed: true }));
          };
          if (tag === "input" && (type === "checkbox" || type === "radio")) {
            const prev = cur.checked;
            const wanted = Boolean(value);
            const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "checked")?.set;
            if (setter) setter.call(cur, wanted);
            else cur.checked = wanted;
            if (cur._valueTracker && typeof cur._valueTracker.setValue === "function") {
              cur._valueTracker.setValue(String(prev));
            }
            fire();
            if (cur.checked !== wanted) return { notDelivered: "Checkbox/radio checked state did not update." };
            return { ok: true, tag, type, delivered: "dom_set_value" };
          }
          if (tag === "select") {
            const prev = cur.value;
            const wanted = String(value);
            const opt =
              Array.from(cur.options || []).find((o) => o.value === wanted) ||
              Array.from(cur.options || []).find((o) => (o.text || "").trim() === wanted);
            if (!opt) return { error: `No option matching "${wanted}" in select.` };
            const setter = Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, "value")?.set;
            if (setter) setter.call(cur, opt.value);
            else cur.value = opt.value;
            if (cur._valueTracker && typeof cur._valueTracker.setValue === "function") {
              cur._valueTracker.setValue(prev);
            }
            fire();
            if (cur.value !== opt.value) return { notDelivered: "Select value did not update." };
            return { ok: true, tag, type: "select", delivered: "dom_set_value" };
          }
          if (tag === "input" || tag === "textarea") {
            const prev = cur.value;
            const wanted = String(value);
            const proto = tag === "textarea" ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
            const setter = Object.getOwnPropertyDescriptor(proto, "value")?.set;
            if (setter) setter.call(cur, wanted);
            else cur.value = wanted;
            if (cur._valueTracker && typeof cur._valueTracker.setValue === "function") {
              cur._valueTracker.setValue(prev);
            }
            fire();
            if (cur.value !== wanted && cur.value === prev && wanted !== prev) {
              return { notDelivered: "Input value did not update." };
            }
            return { ok: true, tag, type: type || tag, delivered: "dom_set_value" };
          }
          if (cur.isContentEditable) {
            const wanted = String(value);
            cur.textContent = wanted;
            fire();
            if (cur.textContent !== wanted) return { notDelivered: "Contenteditable text did not update." };
            return { ok: true, tag, type: "contenteditable", delivered: "dom_set_value" };
          }
          return { invalidElement: `Element <${tag}> does not accept a value.` };
        } catch (error) {
          return { error: String(error?.message || error) };
        }
      },
      args: [args.selector, args.value],
    });
  } catch (error) {
    throw fail("frame_detached", `Frame ${args.frameId} detached during set_value: ${error?.message || error}`);
  }
  const outcome = results?.[0]?.result;
  if (!outcome || outcome.notFound) throw fail("element_not_found", `Selector "${args.selector}" not found in frame ${args.frameId}.`);
  if (outcome.notDelivered) throw fail("input_not_delivered", outcome.notDelivered);
  if (outcome.invalidElement) throw fail("invalid_element", outcome.invalidElement);
  if (outcome.error) throw fail("eval_error", outcome.error);
  return JSON.stringify(outcome);
}

/** Attach local files to an `<input type=file>` inside `frameId` via CDP `DOM.setFileInputFiles`. */
export async function frameUpload(tabId, args) {
  const { frame } = await resolveFrame(tabId, args.frameId, args.expectedDocumentId);
  if (!Array.isArray(args.paths) || args.paths.length === 0) {
    throw fail("eval_error", "frame_upload requires a non-empty `paths` array.");
  }
  const expr = `(() => {
    const queryDeep = ${QUERY_DEEP_SOURCE};
    const el = queryDeep(document, ${JSON.stringify(args.selector)});
    if (!el) throw new Error("__MAHCODE_NOT_FOUND__");
    if (String(el.tagName || "").toUpperCase() !== "INPUT" || String(el.type || "").toLowerCase() !== "file") {
      throw new Error("__MAHCODE_NOT_FILE_INPUT__");
    }
    return el;
  })()`;

  return withFrameCdpTarget(tabId, frame, async ({ sessionId, contextId }) => {
    const evalParams = { expression: expr, returnByValue: false, awaitPromise: false };
    if (contextId !== null && contextId !== undefined) evalParams.contextId = contextId;
    const evaluated = await sendSession(tabId, sessionId, "Runtime.evaluate", evalParams);
    if (evaluated.exceptionDetails) {
      const msg = (evaluated.exceptionDetails.exception && evaluated.exceptionDetails.exception.description) || evaluated.exceptionDetails.text || "";
      if (msg.includes("__MAHCODE_NOT_FOUND__")) {
        throw fail("element_not_found", `Selector "${args.selector}" not found in frame ${args.frameId}.`);
      }
      if (msg.includes("__MAHCODE_NOT_FILE_INPUT__")) {
        throw fail("invalid_element", `Selector "${args.selector}" in frame ${args.frameId} is not an <input type="file">.`);
      }
      throw fail("eval_error", msg || "Failed to locate file input.");
    }
    const objectId = evaluated.result && evaluated.result.objectId;
    if (!objectId) throw fail("element_not_found", `Selector "${args.selector}" did not resolve to a DOM node.`);
    try {
      const { node } = await sendSession(tabId, sessionId, "DOM.describeNode", { objectId });
      if (!node || !node.backendNodeId) {
        throw fail("element_not_found", `Could not resolve backendNodeId for "${args.selector}".`);
      }
      await sendSession(tabId, sessionId, "DOM.setFileInputFiles", {
        files: args.paths,
        backendNodeId: node.backendNodeId,
      });
      const check = await sendSession(tabId, sessionId, "Runtime.callFunctionOn", {
        objectId, functionDeclaration: "function() { return Array.from(this.files, f => ({name: f.name, size: f.size})); }", returnByValue: true,
      });
      const files = check.result?.value;
      if (!Array.isArray(files) || files.length !== args.paths.length) {
        throw fail("eval_error", "File input did not receive the requested files.");
      }
      return JSON.stringify({ ok: true, frameId: args.frameId, count: files.length, files });
    } finally {
      await sendSession(tabId, sessionId, "Runtime.releaseObject", { objectId }).catch(() => {});
    }
  });
}

// ---------------------------------------------------------------- waits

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
