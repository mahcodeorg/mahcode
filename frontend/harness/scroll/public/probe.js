// Frame-by-frame measurement, run inside the page (Chrome and WebKit).
(() => {
  const desc = Object.getOwnPropertyDescriptor(Element.prototype, 'scrollTop');
  let scroller = null;
  let written = 0;
  let prev = null;
  let rec = null;

  const hook = () => {
    const el = document.querySelector('.scroll-thin.overflow-y-auto');
    if (!el || el === scroller) return el;
    scroller = el;
    Object.defineProperty(el, 'scrollTop', {
      configurable: true,
      get() {
        return desc.get.call(this);
      },
      set(value) {
        const before = desc.get.call(this);
        desc.set.call(this, value);
        written += desc.get.call(this) - before;
      },
    });
    return el;
  };

  const snapshot = (el) => {
    const box = el.getBoundingClientRect();
    const top = desc.get.call(el);
    const seen = new Map();
    for (const node of el.querySelectorAll('p, li, pre, .whitespace-pre-wrap')) {
      const r = node.getBoundingClientRect();
      if (r.bottom <= box.top || r.top >= box.bottom || r.height === 0) continue;
      const key = node.textContent.slice(0, 48);
      if (key.includes('§') && !seen.has(key)) seen.set(key, r.top - box.top);
    }
    return { top, seen };
  };

  let last = performance.now();
  const sample = () => {
    const now = performance.now();
    const el = hook();
    if (el && rec) {
      const cur = snapshot(el);
      if (prev) {
        let worst = 0;
        let anchor = null;
        let back = 0;
        for (const [key, y] of cur.seen) {
          const was = prev.seen.get(key);
          if (was === undefined) continue;
          // Movement not explained by native scrolling: layout shift minus JS compensation.
          const shift = y + cur.top - (was + prev.top) - written;
          if (anchor === null) anchor = shift;
          if (Math.abs(shift) > Math.abs(worst)) worst = shift;
          // Text going up while the reader scrolls up is a visible jump.
          if (was - y > back) back = was - y;
        }
        rec.push({
          dt: now - last,
          top: cur.top,
          native: cur.top - prev.top - written,
          written,
          shift: worst,
          back,
          lost: anchor === null && prev.seen.size > 0 && cur.seen.size > 0,
          hasMore: window.__probe.hasMore,
        });
      }
      prev = cur;
      written = 0;
    }
    last = now;
  };

  // Sample after the frame is painted, so ResizeObserver corrections are in.
  const channel = new MessageChannel();
  channel.port1.onmessage = () => {
    sample();
    requestAnimationFrame(tick);
  };
  const tick = () => channel.port2.postMessage(0);
  requestAnimationFrame(tick);

  window.__scroll = {
    start() {
      rec = [];
      prev = null;
      written = 0;
    },
    stop() {
      const frames = rec;
      rec = null;
      const upTo = (f) => frames.filter(f).length;
      const max = (f) => Math.round(frames.reduce((m, x) => Math.max(m, f(x)), 0) * 10) / 10;
      const sum = (f) => Math.round(frames.reduce((m, x) => m + f(x), 0));
      return {
        frames: frames.length,
        maxShift: max((f) => Math.abs(f.shift)),
        shiftFrames: upTo((f) => Math.abs(f.shift) > 1),
        maxBack: max((f) => f.back),
        backFrames: upTo((f) => f.back > 1),
        blank: upTo((f) => f.lost),
        stallMs: sum((f) => (f.hasMore && f.top < 1 ? f.dt : 0)),
        longFrames: upTo((f) => f.dt > 50),
        maxFrameMs: max((f) => f.dt),
        scrolledPx: -sum((f) => f.native),
        requests: window.__probe.requests,
        items: window.__probe.items,
      };
    },
  };
})();
