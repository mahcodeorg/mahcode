import { test } from "node:test";
import assert from "node:assert/strict";
import { EXTENSION_CAPABILITIES, handleReloadMessage } from "../extension/lib/reload.js";

test("EXTENSION_CAPABILITIES advertises reload", () => {
  assert.ok(EXTENSION_CAPABILITIES.includes("reload"));
});

test("handleReloadMessage posts ack, disconnects native port, then calls reload in order", async () => {
  const events = [];
  const port = {
    postMessage: (msg) => events.push(["postMessage", msg]),
    disconnect: () => events.push(["disconnect"]),
  };
  await new Promise((resolve) => {
    handleReloadMessage(
      { id: 42, type: "reload" },
      port,
      () => {
        events.push(["reload"]);
        resolve();
      },
      { delayMs: 15 },
    );
    // Ack is sent synchronously before the flush delay.
    assert.deepEqual(events, [["postMessage", { id: 42, ack: true }]]);
  });
  assert.deepEqual(events, [
    ["postMessage", { id: 42, ack: true }],
    ["disconnect"],
    ["reload"],
  ]);
});
