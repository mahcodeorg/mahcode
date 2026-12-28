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
    return { top, seen, pinned: el.scrollHeight - top - el.clientHeight < 1 };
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
          // A view still at the bottom is meant to follow a streaming reply.
          if (prev.pinned && (cur.pinned || Math.abs(shift + written) < 0.5)) continue;
          if (Math.abs(shift) > Math.abs(worst)) worst = shift;
          // Text going up while the reader scrolls up is a visible jump.
          if (was - y > back) back = was - y;
        }
        if (Math.abs(worst) > 1) {
          const box = el.getBoundingClientRect();
          (window.__why ||= []).push({
            shift: Math.round(worst), written: Math.round(written), top: Math.round(cur.top),
            moved: [...cur.seen].filter(([k]) => prev.seen.has(k)).map(([k, y]) => `${k.split(' ')[0]}@${Math.round(y)}:${Math.round(y + cur.top - prev.seen.get(k) - prev.top - written)}`).slice(0, 12).join(' '),
            imgs: [...el.querySelectorAll('img')].map((i) => [Math.round(i.getBoundingClientRect().top - box.top), Math.round(i.getBoundingClientRect().height), i.complete ? 1 : 0].join('/')).join(' '),
          });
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

  // Sample exactly what gets painted: inside the rendering step, after the
  // app's ResizeObservers (observers run in creation order, and this one is
  // created once the app has mounted). A task after rAF can see states that are
  // never painted, such as a loaded image not yet compensated for.
  const sentinel = document.createElement('div');
  sentinel.style.cssText = 'position:fixed;top:0;left:0;height:1px;width:1px;visibility:hidden';
  let observer = null;
  const tick = () => {
    if (!observer && hook() && window.__probe.items > 0) {
      document.body.appendChild(sentinel);
      observer = new ResizeObserver(sample);
      observer.observe(sentinel);
    }
    sentinel.style.width = sentinel.style.width === '1px' ? '2px' : '1px';
    requestAnimationFrame(tick);
  };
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
