import { test } from "node:test";
import assert from "node:assert/strict";
import { screenshot, resetCdpState } from "../extension/lib/cdp.js";

test("inactive screenshot uses CDP without activating the tab and rejects blank pixels", async () => {
  resetCdpState();
  const calls = [];
  const event = { addListener() {} };
  globalThis.chrome = { tabs: { get: async () => ({ active: false }), onRemoved: event, onUpdated: event },
    debugger: { attach: async () => {}, onDetach: event, onEvent: event,
      sendCommand: async (target, method, params) => {
        calls.push({ target, method, params });
        if (method === "Page.getLayoutMetrics") return { cssVisualViewport: { clientWidth: 2, clientHeight: 2 } };
        if (method === "Page.captureScreenshot") return { data: btoa("png") };
        return {};
      } } };
  let pixels = new Uint8ClampedArray(16).fill(255);
  globalThis.createImageBitmap = async () => ({ close() {} });
  globalThis.OffscreenCanvas = class { getContext() { return { drawImage() {}, getImageData: () => ({ data: pixels }) }; }
    async convertToBlob() { return new Blob(["jpeg"]); } };
  await assert.rejects(screenshot(7), { directCode: "blank_capture" });
  pixels[4] = 0;
  const shot = await screenshot(7);
  assert.equal(shot.data, btoa("jpeg"));
  assert.deepEqual(calls.filter(c => c.method === "Emulation.setFocusEmulationEnabled").map(c => c.params.enabled), [true, false, true, false]);
  assert.ok(calls.filter(c => c.method === "Page.captureScreenshot").every(c => c.params.fromSurface && c.params.captureBeyondViewport));
  assert.ok(calls.every(c => c.target.tabId === 7));
  delete globalThis.createImageBitmap;
  delete globalThis.OffscreenCanvas;
});
