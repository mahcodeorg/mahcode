// Control-message reload handler for the unpacked mahcode extension.
// Advertised in `hello` via `capabilities: ["reload"]`.

export const EXTENSION_CAPABILITIES = ["reload"];

/**
 * Handle a native-host `{ id, type: "reload" }` control message:
 * 1. Immediately post `{ id, ack: true }` back to the host.
 * 2. After a brief flush delay, disconnect the native port cleanly and invoke
 *    `reload()` (`chrome.runtime.reload()`), so Chrome reloads the unpacked
 *    extension from disk and reconnects a fresh native host.
 */
export function handleReloadMessage(message, port, reload, { delayMs = 75 } = {}) {
  try {
    port && port.postMessage({ id: message.id, ack: true });
  } catch (error) {
    console.warn("mahcode: reload ack failed", error);
  }
  const finish = () => {
    try {
      port && typeof port.disconnect === "function" && port.disconnect();
    } catch {}
    reload();
  };
  if (delayMs > 0) setTimeout(finish, delayMs);
  else finish();
}
