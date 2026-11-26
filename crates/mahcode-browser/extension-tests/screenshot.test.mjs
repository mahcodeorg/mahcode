import { test } from "node:test";
import assert from "node:assert/strict";
import { isBlankPixels, screenshot, resetCdpState } from "../extension/lib/cdp.js";

function fillRgba(width, height, r, g, b, a = 255) {
  const buf = new Uint8ClampedArray(width * height * 4);
  for (let i = 0; i < buf.length; i += 4) {
    buf[i] = r;
    buf[i + 1] = g;
    buf[i + 2] = b;
    buf[i + 3] = a;
  }
  return buf;
}

test("isBlankPixels detects exact uniform, near-uniform grey (#f5f5f5 +/- noise), and blank-with-badge captures", () => {
  // Pure white and uniform light grey (#f5f5f5).
  assert.equal(isBlankPixels(fillRgba(64, 64, 255, 255, 255), 64, 64), true);
  assert.equal(isBlankPixels(fillRgba(64, 64, 245, 245, 245), 64, 64), true);

  // Near-uniform #f5f5f5 with +/- 2 JPEG/dithering variation (spread = 4 < 6).
  const noisy = fillRgba(64, 64, 245, 245, 245);
  for (let i = 0; i < noisy.length; i += 4) {
    const delta = ((i / 4) % 5) - 2; // -2..+2 => spread 4
    noisy[i] += delta;
    noisy[i + 1] += delta;
    noisy[i + 2] += delta;
  }
  assert.equal(isBlankPixels(noisy, 64, 64), true);

  // Blank #f5f5f5 viewport with ONLY the bottom-right Stop badge painted purple.
  const withBadge = fillRgba(800, 600, 245, 245, 245);
  for (let y = 560; y < 592; y++) {
    for (let x = 600; x < 792; x++) {
      const idx = (y * 800 + x) * 4;
      withBadge[idx] = 124;
      withBadge[idx + 1] = 58;
      withBadge[idx + 2] = 237;
    }
  }
  assert.equal(isBlankPixels(withBadge, 800, 600), true);

  // Real content (spread >= 6 in main content area) is NOT blank.
  const content = fillRgba(64, 64, 245, 245, 245);
  for (let y = 16; y < 32; y++) {
    for (let x = 16; x < 32; x++) {
      const idx = (y * 64 + x) * 4;
      content[idx] = 34;
      content[idx + 1] = 34;
      content[idx + 2] = 34;
    }
  }
  assert.equal(isBlankPixels(content, 64, 64), false);
});

test("inactive screenshot tries fallback strategies without activating the tab and rejects when all remain blank", async () => {
  resetCdpState();
  const calls = [];
  const event = { addListener() {} };
  let captureIndex = 0;
  let framesByAttempt = [];

  globalThis.chrome = {
    tabs: { get: async () => ({ active: false }), onRemoved: event, onUpdated: event },
    debugger: {
      attach: async () => {},
      onDetach: event,
      onEvent: event,
      sendCommand: async (target, method, params) => {
        calls.push({ target, method, params });
        if (method === "Page.getLayoutMetrics") {
          return { cssVisualViewport: { clientWidth: 16, clientHeight: 16, pageX: 0, pageY: 200 } };
        }
        if (method === "Page.captureScreenshot") {
          const idx = captureIndex++;
          return { data: btoa(`frame-${idx}`) };
        }
        return {};
      },
    },
  };

  let drawIndex = 0;
  globalThis.createImageBitmap = async () => ({ close() {} });
  globalThis.OffscreenCanvas = class {
    getContext() {
      const idx = drawIndex++;
      return {
        drawImage() {},
        getImageData: () => ({ data: framesByAttempt[idx] || fillRgba(16, 16, 245, 245, 245) }),
      };
    }
    async convertToBlob() {
      return new Blob(["jpeg-ok"]);
    }
  };

  // All 3 strategies return near-uniform #f5f5f5 => blank_capture.
  const nearGrey = fillRgba(16, 16, 245, 245, 245);
  nearGrey[0] = 247; // spread = 2 < 6
  framesByAttempt = [nearGrey, nearGrey, nearGrey];
  await assert.rejects(screenshot(7), { directCode: "blank_capture" });

  // Verify strategy progression: viewport surface -> beyondViewport with pageY -> deviceMetricsOverride + clear.
  const shotCalls = calls.filter((c) => c.method === "Page.captureScreenshot");
  assert.equal(shotCalls.length, 3);
  assert.equal(shotCalls[0].params.captureBeyondViewport, false);
  assert.equal(shotCalls[1].params.captureBeyondViewport, true);
  assert.equal(shotCalls[1].params.clip.y, 200);
  assert.equal(shotCalls[2].params.captureBeyondViewport, false);
  assert.ok(calls.some((c) => c.method === "Page.setWebLifecycleState" && c.params.state === "active"));
  assert.ok(calls.some((c) => c.method === "Emulation.setDeviceMetricsOverride"));
  assert.ok(calls.some((c) => c.method === "Emulation.clearDeviceMetricsOverride"));
  assert.deepEqual(
    calls.filter((c) => c.method === "Emulation.setFocusEmulationEnabled").map((c) => c.params.enabled),
    [true, false],
  );

  // Strategy 1 blank -> Strategy 2 returns real pixels => succeeds without needing Strategy 3.
  calls.length = 0;
  captureIndex = 0;
  drawIndex = 0;
  const realFrame = fillRgba(16, 16, 245, 245, 245);
  realFrame[0] = 20;
  framesByAttempt = [nearGrey, realFrame];
  const shot = await screenshot(7);
  assert.equal(shot.data, btoa("jpeg-ok"));
  assert.equal(calls.filter((c) => c.method === "Page.captureScreenshot").length, 2);
  assert.equal(calls.some((c) => c.method === "Emulation.setDeviceMetricsOverride"), false);
  assert.ok(calls.every((c) => c.target.tabId === 7));

  delete globalThis.createImageBitmap;
  delete globalThis.OffscreenCanvas;
});

test("screenshot re-attaches and retries once on mid-command detach with consistent awake state", async () => {
  resetCdpState();
  const calls = [];
  const detachListeners = new Set();
  const noop = { addListener() {} };
  let attachCalls = 0;
  let captureAttempts = 0;
  const realFrame = fillRgba(16, 16, 245, 245, 245);
  realFrame[0] = 20;

  globalThis.chrome = {
    tabs: { get: async () => ({ active: false }), onRemoved: noop, onUpdated: noop },
    debugger: {
      attach: async () => { attachCalls += 1; },
      onDetach: { addListener: (fn) => detachListeners.add(fn) },
      onEvent: noop,
      sendCommand: async (target, method, params) => {
        calls.push({ target, method, params });
        if (method === "Page.getLayoutMetrics") {
          return { cssVisualViewport: { clientWidth: 16, clientHeight: 16, pageX: 0, pageY: 0 } };
        }
        if (method === "Page.captureScreenshot") {
          captureAttempts += 1;
          if (captureAttempts === 1) {
            for (const fn of detachListeners) fn({ tabId: 7 }, "target_closed");
            throw new Error("Detached while handling command.");
          }
          return { data: btoa("real-frame") };
        }
        return {};
      },
    },
  };
  globalThis.createImageBitmap = async () => ({ close() {} });
  globalThis.OffscreenCanvas = class {
    getContext() {
      return { drawImage() {}, getImageData: () => ({ data: realFrame }) };
    }
    async convertToBlob() { return new Blob(["jpeg-recovered"]); }
  };

  try {
    const shot = await screenshot(7);
    assert.equal(shot.data, btoa("jpeg-recovered"));
    assert.equal(attachCalls, 2);
    assert.equal(captureAttempts, 2);
    assert.equal(
      calls.filter((c) => c.method === "Page.setWebLifecycleState" && c.params.state === "active").length,
      2,
    );
    assert.deepEqual(
      calls.filter((c) => c.method === "Emulation.setFocusEmulationEnabled").map((c) => c.params.enabled),
      [true, true, false],
    );
  } finally {
    delete globalThis.createImageBitmap;
    delete globalThis.OffscreenCanvas;
  }
});

test("screenshot blurs active element and retries once when attach is blocked by a foreign chrome-extension:// iframe", async () => {
  resetCdpState();
  const calls = [];
  const noop = { addListener() {} };
  let attachCalls = 0;
  let overlayDismissed = false;
  const realFrame = fillRgba(16, 16, 245, 245, 245);
  realFrame[0] = 20;

  globalThis.chrome = {
    tabs: { get: async () => ({ active: false }), onRemoved: noop, onUpdated: noop },
    scripting: {
      executeScript: async ({ target, func }) => {
        assert.equal(target.tabId, 7);
        const prevDoc = globalThis.document;
        const fakeInput = { blur() { overlayDismissed = true; } };
        globalThis.document = { activeElement: fakeInput, body: {}, documentElement: {} };
        try {
          func();
        } finally {
          globalThis.document = prevDoc;
        }
        return [{ result: undefined }];
      },
    },
    debugger: {
      attach: async () => {
        attachCalls += 1;
        if (!overlayDismissed) {
          throw new Error("Cannot access a chrome-extension:// URL of different extension");
        }
      },
      onDetach: noop,
      onEvent: noop,
      sendCommand: async (target, method, params) => {
        calls.push({ target, method, params });
        if (method === "Page.getLayoutMetrics") {
          return { cssVisualViewport: { clientWidth: 16, clientHeight: 16, pageX: 0, pageY: 0 } };
        }
        if (method === "Page.captureScreenshot") {
          return { data: btoa("after-blur") };
        }
        return {};
      },
    },
  };
  globalThis.createImageBitmap = async () => ({ close() {} });
  globalThis.OffscreenCanvas = class {
    getContext() {
      return { drawImage() {}, getImageData: () => ({ data: realFrame }) };
    }
    async convertToBlob() { return new Blob(["jpeg-after-blur"]); }
  };

  try {
    const shot = await screenshot(7);
    assert.equal(shot.data, btoa("jpeg-after-blur"));
    assert.equal(overlayDismissed, true);
    assert.equal(attachCalls, 2);
    assert.deepEqual(
      calls.filter((c) => c.method === "Emulation.setFocusEmulationEnabled").map((c) => c.params.enabled),
      [true, false],
    );
  } finally {
    delete globalThis.createImageBitmap;
    delete globalThis.OffscreenCanvas;
  }
});

test("active screenshot re-attaches and retries once on Debugger is not attached", async () => {
  resetCdpState();
  const noop = { addListener() {} };
  let attachCalls = 0;
  let captureAttempts = 0;
  const realFrame = fillRgba(16, 16, 245, 245, 245);
  realFrame[0] = 20;

  globalThis.chrome = {
    tabs: { get: async () => ({ active: true }), onRemoved: noop, onUpdated: noop },
    debugger: {
      attach: async () => { attachCalls += 1; },
      onDetach: noop,
      onEvent: noop,
      sendCommand: async (_target, method) => {
        if (method === "Page.getLayoutMetrics") {
          return { cssVisualViewport: { clientWidth: 16, clientHeight: 16, pageX: 0, pageY: 0 } };
        }
        if (method === "Page.captureScreenshot") {
          captureAttempts += 1;
          if (captureAttempts === 1) throw new Error("Debugger is not attached");
          return { data: btoa("active-ok") };
        }
        return {};
      },
    },
  };
  globalThis.createImageBitmap = async () => ({ close() {} });
  globalThis.OffscreenCanvas = class {
    getContext() {
      return { drawImage() {}, getImageData: () => ({ data: realFrame }) };
    }
    async convertToBlob() { return new Blob(["jpeg-active"]); }
  };

  try {
    const shot = await screenshot(7);
    assert.equal(shot.data, btoa("jpeg-active"));
    assert.equal(attachCalls, 2);
    assert.equal(captureAttempts, 2);
  } finally {
    delete globalThis.createImageBitmap;
    delete globalThis.OffscreenCanvas;
  }
});
