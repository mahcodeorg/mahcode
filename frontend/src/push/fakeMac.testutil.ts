// A stand-in for the Mac app's bridge in the push tests.

import type { MacBridge } from '../lib/platform';

export function fakeMacShell(options: { old?: boolean; early?: Record<string, unknown> } = {}) {
  const target = new EventTarget();
  const sent: Record<string, unknown>[] = [];
  let state = 'prompt';
  const bridge: MacBridge = {
    postMessage: async (message) => {
      sent.push(message);
      const op = message.op as string;
      if (options.old) throw new Error(`unknown bridge op: ${op}`);
      if (op === 'push.info') {
        return { configured: true, environment: 'production', appId: 'dev.mahcode.app', deviceName: 'Test Mac' };
      }
      if (op === 'push.permission') return state;
      if (op === 'push.requestPermission') return (state = 'granted');
      if (op === 'push.drain') return { taps: [], ...options.early };
      // As the app does: the token follows the call as an event.
      if (op === 'push.register') queueMicrotask(() => target.dispatchEvent(new CustomEvent('mahcode:push-token', { detail: 'mac-token' })));
      return true;
    },
  };
  return {
    bridge,
    target,
    sent,
    ops: () => sent.map((m) => m.op),
    emit: (name: string, detail: unknown) => target.dispatchEvent(new CustomEvent(name, { detail })),
  };
}
