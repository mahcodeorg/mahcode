// Page agent, injected into the isolated world of a tab. Builds an
// accessibility-style outline with stable ref_N ids and acts on refs.
// Re-injection is a no-op: state lives on `globalThis.__mahcode`.

(() => {
  if (globalThis.__mahcode) return;

  const refs = new Map(); // ref -> WeakRef(element)
  const ids = new WeakMap(); // element -> ref
  let counter = 0;

  const INTERACTIVE_TAGS = new Set(["A", "BUTTON", "INPUT", "SELECT", "TEXTAREA", "SUMMARY", "DETAILS", "OPTION"]);
  const INTERACTIVE_ROLES = new Set([
    "button", "link", "checkbox", "radio", "switch", "tab", "menuitem", "menuitemcheckbox", "menuitemradio",
    "option", "combobox", "textbox", "searchbox", "slider", "spinbutton", "treeitem", "gridcell",
  ]);
  const SKIP_TAGS = new Set(["SCRIPT", "STYLE", "NOSCRIPT", "TEMPLATE", "META", "LINK", "HEAD"]);
  // Injected first by lib/page.js.
  const { isSensitiveField, maskPatterns } = globalThis.__mahcodeMask;

  function refFor(el) {
    let ref = ids.get(el);
    if (!ref) {
      ref = `ref_${++counter}`;
      ids.set(el, ref);
      refs.set(ref, new WeakRef(el));
    }
    return ref;
  }

  function byRef(ref) {
    const el = refs.get(ref) && refs.get(ref).deref();
    if (!el || !el.isConnected) {
      throw new Error(`${ref} is gone from the page (it changed). Call browser_read_page or browser_find again.`);
    }
    return el;
  }

  function implicitRole(el) {
    const tag = el.tagName;
    const type = (el.getAttribute("type") || "").toLowerCase();
    switch (tag) {
      case "A": return el.hasAttribute("href") ? "link" : "generic";
      case "BUTTON": return "button";
      case "SELECT": return el.multiple ? "listbox" : "combobox";
      case "TEXTAREA": return "textbox";
      case "OPTION": return "option";
      case "IMG": return "img";
      case "NAV": return "navigation";
      case "MAIN": return "main";
      case "HEADER": return "banner";
      case "FOOTER": return "contentinfo";
      case "ASIDE": return "complementary";
      case "FORM": return "form";
      case "UL": case "OL": return "list";
      case "LI": return "listitem";
      case "TABLE": return "table";
      case "TR": return "row";
      case "TD": return "cell";
      case "TH": return "columnheader";
      case "DIALOG": return "dialog";
      case "SUMMARY": return "button";
      case "LABEL": return "label";
      case "H1": case "H2": case "H3": case "H4": case "H5": case "H6": return "heading";
      case "INPUT":
        if (["button", "submit", "reset", "image"].includes(type)) return "button";
        if (type === "checkbox") return "checkbox";
        if (type === "radio") return "radio";
        if (type === "range") return "slider";
        if (type === "number") return "spinbutton";
        if (type === "search") return "searchbox";
        if (type === "file") return "button";
        if (type === "hidden") return "";
        return "textbox";
      default: return "";
    }
  }

  function role(el) {
    return (el.getAttribute("role") || "").split(" ")[0] || implicitRole(el);
  }

  function clean(text, max = 120) {
    const t = (text || "").replace(/\s+/g, " ").trim();
    return t.length > max ? `${t.slice(0, max)}…` : t;
  }

  function labelText(el) {
    const labelledby = el.getAttribute("aria-labelledby");
    if (labelledby) {
      const text = labelledby.split(/\s+/).map((id) => {
        const node = el.ownerDocument.getElementById(id);
        return node ? node.innerText || node.textContent : "";
      }).join(" ");
      if (clean(text)) return clean(text);
    }
    const aria = el.getAttribute("aria-label");
    if (aria) return clean(aria);
    if (el.labels && el.labels.length) return clean(Array.from(el.labels).map((l) => l.innerText).join(" "));
    return "";
  }

  function accessibleName(el) {
    const label = labelText(el);
    if (label) return label;
    const tag = el.tagName;
    if (tag === "IMG") return clean(el.getAttribute("alt") || el.getAttribute("title"));
    if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT") {
      return clean(el.getAttribute("placeholder") || el.getAttribute("title") || el.getAttribute("name") ||
        (["button", "submit", "reset"].includes(el.type) ? el.value : ""));
    }
    const r = role(el);
    if (["button", "link", "heading", "tab", "menuitem", "option", "checkbox", "radio", "label", "cell",
      "columnheader", "listitem", "treeitem", "switch"].includes(r)) {
      return clean(el.innerText || el.textContent || el.getAttribute("title"));
    }
    return clean(el.getAttribute("title"));
  }

  function isVisible(el) {
    if (!el.getClientRects().length) return false;
    const style = getComputedStyle(el);
    return style.visibility !== "hidden" && style.display !== "none" && Number(style.opacity) !== 0;
  }

  function inViewport(el) {
    const r = el.getBoundingClientRect();
    return r.bottom > 0 && r.right > 0 && r.top < innerHeight && r.left < innerWidth && r.width > 0 && r.height > 0;
  }

  function isInteractive(el) {
    if (INTERACTIVE_TAGS.has(el.tagName)) return !(el.tagName === "INPUT" && el.type === "hidden");
    if (INTERACTIVE_ROLES.has(role(el))) return true;
    if (el.isContentEditable && (!el.parentElement || !el.parentElement.isContentEditable)) return true;
    if (el.hasAttribute("onclick") || el.getAttribute("tabindex") === "0") return true;
    return false;
  }

  function state(el) {
    const bits = [];
    const tag = el.tagName;
    if (tag === "INPUT" || tag === "TEXTAREA") {
      if (el.type === "checkbox" || el.type === "radio") bits.push(el.checked ? "checked" : "unchecked");
      else if (el.type !== "file" && el.value) {
        bits.push(`value="${isSensitiveField(el) ? "[redacted]" : maskPatterns(clean(el.value, 80))}"`);
      }
      if (tag === "INPUT" && !["text", "checkbox", "radio", "button", "submit"].includes(el.type)) bits.push(`type=${el.type}`);
    }
    if (tag === "SELECT") {
      const opt = el.selectedOptions && el.selectedOptions[0];
      if (opt) bits.push(`selected="${clean(opt.text, 60)}"`);
    }
    if (tag === "A" && el.getAttribute("href")) bits.push(`href="${clean(el.getAttribute("href"), 100)}"`);
    if (el.disabled || el.getAttribute("aria-disabled") === "true") bits.push("disabled");
    const expanded = el.getAttribute("aria-expanded");
    if (expanded) bits.push(`expanded=${expanded}`);
    if (el.getAttribute("aria-selected") === "true") bits.push("selected");
    if (role(el) === "heading") bits.push(`level=${el.getAttribute("aria-level") || el.tagName.slice(1)}`);
    return bits.length ? ` ${bits.join(" ")}` : "";
  }

  function children(el) {
    const list = [];
    if (el.shadowRoot) list.push(...el.shadowRoot.children);
    if (el.tagName === "SLOT") list.push(...el.assignedElements());
    list.push(...el.children);
    if (el.tagName === "IFRAME") {
      try {
        if (el.contentDocument && el.contentDocument.body) list.push(el.contentDocument.body);
      } catch {}
    }
    return list;
  }

  function directText(el) {
    let text = "";
    for (const node of el.childNodes) if (node.nodeType === 3) text += node.textContent;
    return clean(text, 200);
  }

  function readPage({ filter = "all", depth = 15, ref_id, max_chars = 50000 } = {}) {
    const root = ref_id ? byRef(ref_id) : document.body || document.documentElement;
    const lines = [];
    let size = 0;
    let truncated = false;
    const interactiveOnly = filter === "interactive";

    const walk = (el, level) => {
      if (truncated || SKIP_TAGS.has(el.tagName) || el.id === "__mahcode_badge" || (overlay && el === overlay.host)) return;
      if (!isVisible(el) && el.tagName !== "BODY" && !(el.tagName === "INPUT" && el.type === "file")) return;
      const r = role(el);
      const interactive = isInteractive(el);
      let shown = false;
      if (interactiveOnly) {
        if (interactive && inViewport(el)) {
          push(`${"  ".repeat(0)}- ${r || el.tagName.toLowerCase()} "${accessibleName(el)}" [${refFor(el)}]${state(el)}`);
        }
      } else {
        const name = accessibleName(el);
        const text = interactive || ["heading", "link", "button"].includes(r) ? "" : directText(el);
        if (interactive || (r && r !== "generic") || name || text) {
          const label = r || el.tagName.toLowerCase();
          const ref = interactive || r ? ` [${refFor(el)}]` : "";
          push(`${"  ".repeat(level)}- ${label}${name ? ` "${name}"` : ""}${ref}${state(el)}${text ? `: ${text}` : ""}`);
          shown = true;
        }
      }
      if (level >= depth || (interactive && !interactiveOnly && el.tagName !== "DETAILS")) return;
      for (const child of children(el)) walk(child, shown ? level + 1 : level);
    };
    const push = (line) => {
      if (size + line.length > max_chars) {
        truncated = true;
        return;
      }
      lines.push(line);
      size += line.length + 1;
    };
    walk(root, 0);
    const header = `${document.title} — ${location.href}\nviewport ${innerWidth}x${innerHeight}, scrolled ${Math.round(scrollY)}/${Math.round(document.documentElement.scrollHeight - innerHeight)}`;
    const body = lines.length ? lines.join("\n") : interactiveOnly ? "(no visible interactive elements in the viewport)" : "(empty page)";
    return `${header}\n${body}${truncated ? `\n… truncated at ${max_chars} chars; narrow with ref_id or filter: "interactive"` : ""}`;
  }

  function find({ query }) {
    const words = clean(query, 500).toLowerCase().split(/\s+/).filter((w) => w.length > 1);
    if (!words.length) throw new Error("query is empty");
    const scored = [];
    const visit = (el) => {
      if (SKIP_TAGS.has(el.tagName)) return;
      if (isInteractive(el) || ["heading", "img", "dialog", "form", "navigation", "table"].includes(role(el))) {
        if (isVisible(el)) {
          const name = accessibleName(el);
          const hay = `${role(el)} ${el.tagName} ${name} ${el.id} ${el.getAttribute("name") || ""} ${el.getAttribute("placeholder") || ""} ${el.className && el.className.baseVal === undefined ? el.className : ""} ${el.getAttribute("type") || ""}`.toLowerCase();
          let score = 0;
          for (const word of words) if (hay.includes(word)) score += name.toLowerCase().includes(word) ? 3 : 1;
          if (score) {
            if (inViewport(el)) score += 0.5;
            scored.push({ el, score, name });
          }
        }
      }
      for (const child of children(el)) visit(child);
    };
    visit(document.body || document.documentElement);
    scored.sort((a, b) => b.score - a.score);
    const top = scored.slice(0, 20);
    if (!top.length) return `No elements match "${query}". Try browser_read_page.`;
    return top
      .map(({ el, name }) => `- ${role(el) || el.tagName.toLowerCase()} "${name}" [${refFor(el)}]${state(el)}${inViewport(el) ? "" : " (off-screen)"}`)
      .join("\n");
  }

  function setNativeValue(el, value) {
    const proto = el.tagName === "TEXTAREA" ? HTMLTextAreaElement.prototype : el.tagName === "SELECT" ? HTMLSelectElement.prototype : HTMLInputElement.prototype;
    const setter = Object.getOwnPropertyDescriptor(proto, "value").set;
    setter.call(el, value);
  }

  function formInput({ ref, value }) {
    const el = byRef(ref);
    el.scrollIntoView({ block: "center", inline: "center" });
    el.focus && el.focus();
    const fire = (type) => el.dispatchEvent(new Event(type, { bubbles: true }));
    if (el.tagName === "SELECT") {
      const wanted = String(value);
      const option = Array.from(el.options).find((o) => o.value === wanted) ||
        Array.from(el.options).find((o) => clean(o.text).toLowerCase() === wanted.toLowerCase());
      if (!option) throw new Error(`No option "${wanted}" in ${ref}. Options: ${Array.from(el.options).map((o) => clean(o.text, 40)).join(", ")}`);
      setNativeValue(el, option.value);
      fire("input");
      fire("change");
      return `Selected "${clean(option.text)}" in ${ref}`;
    }
    if (el.tagName === "INPUT" && (el.type === "checkbox" || el.type === "radio")) {
      const want = value === true || value === "true" || value === 1 || value === "on";
      if (el.checked !== want) el.click();
      return `${ref} is now ${el.checked ? "checked" : "unchecked"}`;
    }
    if (el.tagName === "INPUT" || el.tagName === "TEXTAREA") {
      setNativeValue(el, String(value));
      fire("input");
      fire("change");
      return `Set ${ref}`;
    }
    if (el.isContentEditable) {
      el.textContent = String(value);
      el.dispatchEvent(new InputEvent("input", { bubbles: true }));
      return `Set ${ref}`;
    }
    throw new Error(`${ref} (${el.tagName.toLowerCase()}) is not a form field`);
  }

  function pageText({ max_chars = 50000 } = {}) {
    const main = document.querySelector("main, article, [role=main]");
    const source = main && clean(main.innerText, 1e9).length > 200 ? main : document.body;
    const text = (source ? source.innerText : "").replace(/\n{3,}/g, "\n\n").trim();
    const head = `${document.title} — ${location.href}\n\n`;
    return head + (text.length > max_chars ? `${text.slice(0, max_chars)}\n… truncated at ${max_chars} chars` : text);
  }

  /** Viewport (CSS px) center of a ref after scrolling it into view. */
  function refCenter({ ref }) {
    const el = byRef(ref);
    el.scrollIntoView({ block: "center", inline: "center" });
    const r = el.getBoundingClientRect();
    let x = r.left + r.width / 2;
    let y = r.top + r.height / 2;
    // Elements inside same-origin iframes: add the frame offsets.
    let win = el.ownerDocument.defaultView;
    while (win && win !== window && win.frameElement) {
      const fr = win.frameElement.getBoundingClientRect();
      x += fr.left;
      y += fr.top;
      win = win.parent;
    }
    return { x, y };
  }

  function markForUpload({ ref, token }) {
    const el = byRef(ref);
    if (!(el.tagName === "INPUT" && el.type === "file")) throw new Error(`${ref} is not a file input`);
    el.setAttribute("data-mahcode-upload", token);
    return true;
  }

  // The control overlay: "mahcode is controlling this tab" + Stop. A closed
  // shadow root keeps it out of innerText, read_page/find and page scripts.
  let overlay = null; // { host, label, button }

  const OVERLAY_CSS = `
    .panel { display: flex; align-items: center; gap: 8px; padding: 4px 4px 4px 10px; border-radius: 14px;
      background: rgba(124,58,237,.94); color: #fff; font: 12px/1.4 -apple-system, system-ui, sans-serif;
      box-shadow: 0 2px 8px rgba(0,0,0,.25); pointer-events: auto; }
    .panel.stopped { background: rgba(63,63,70,.94); padding-right: 10px; }
    button { border: 0; border-radius: 10px; padding: 2px 10px; background: #fff; color: #b91c1c;
      font: 600 12px/1.4 -apple-system, system-ui, sans-serif; cursor: pointer; }
    button:hover { background: #fee2e2; }
    button:focus-visible { outline: 2px solid #fff; outline-offset: 2px; }
    button[hidden] { display: none; }`;

  function overlayElements() {
    if (overlay && overlay.host.isConnected) return overlay;
    const host = document.createElement("div");
    host.id = "__mahcode_badge";
    for (const [name, value] of [["all", "initial"], ["position", "fixed"], ["z-index", "2147483647"],
      ["bottom", "8px"], ["right", "8px"], ["pointer-events", "none"], ["display", "block"]]) {
      host.style.setProperty(name, value, "important");
    }
    const root = host.attachShadow({ mode: "closed" });
    const style = document.createElement("style");
    style.textContent = OVERLAY_CSS;
    const panel = document.createElement("div");
    panel.className = "panel";
    panel.setAttribute("role", "status");
    const label = document.createElement("span");
    const button = document.createElement("button");
    button.type = "button";
    button.textContent = "Stop";
    button.title = "Stop the mahcode agent";
    button.setAttribute("aria-label", "Stop the mahcode agent controlling this tab");
    button.addEventListener("click", onStop);
    panel.append(label, button);
    root.append(style, panel);
    (document.body || document.documentElement).appendChild(host);
    overlay = { host, panel, label, button };
    return overlay;
  }

  function setOverlay(stateName, note) {
    const o = overlayElements();
    const stopped = stateName === "stopped";
    o.panel.classList.toggle("stopped", stopped);
    o.button.hidden = stopped;
    o.button.disabled = stateName === "stopping";
    o.label.textContent = note || (stopped ? "mahcode stopped" : stateName === "stopping" ? "Stopping…" : "mahcode is controlling this tab");
  }

  function onStop(event) {
    // Synthetic clicks (page scripts) never stop the agent. Agent clicks are
    // refused on this rect by the worker (overlayHit) and while its input runs.
    if (!event.isTrusted) return;
    event.preventDefault();
    event.stopPropagation();
    setOverlay("stopping");
    try {
      chrome.runtime.sendMessage({ type: "stop" }, (reply) => {
        void chrome.runtime.lastError;
        if (reply && reply.ok) setOverlay("stopped");
        else setOverlay("controlling", (reply && reply.error) || "Stop failed — use the mahcode toolbar button");
      });
    } catch {
      setOverlay("controlling", "Stop failed — use the mahcode toolbar button");
    }
  }

  function showControlled() {
    setOverlay("controlling");
    return true;
  }

  function showStopped() {
    if (overlay && overlay.host.isConnected) setOverlay("stopped");
    return true;
  }

  /** Whether viewport point (CSS px) lies on the overlay (with a small margin). */
  function overlayHit({ x, y }) {
    if (!overlay || !overlay.host.isConnected) return false;
    const r = overlay.host.getBoundingClientRect();
    const m = 6;
    return x >= r.left - m && x <= r.right + m && y >= r.top - m && y <= r.bottom + m;
  }

  globalThis.__mahcode = {
    readPage, find, formInput, pageText, refCenter, markForUpload, showControlled, showStopped, overlayHit,
  };
})();
