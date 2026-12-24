// Shared harness for the app-wake reconnect tests: fake page visibility, a
// "suspend" that moves the clock without running timers, and the real
// `useWorkspaceSocket` wiring over a fake relay or fake direct WebSockets.

import { act, createElement } from 'react';
import { createRoot } from 'react-dom/client';
import { vi } from 'vitest';
import type { MahcodeSocket } from '../api/ws';
import type { ServerConfig } from '../store/servers';
import { useWorkspaceSocket } from './useWorkspaceSocket';

export function setVisibility(state: 'visible' | 'hidden'): void {
  Object.defineProperty(document, 'visibilityState', { configurable: true, value: state });
  document.dispatchEvent(new Event('visibilitychange'));
}

/** Background the app, let `ms` pass with all JS frozen, then foreground it. */
export function suspendFor(ms: number): void {
  setVisibility('hidden');
  vi.setSystemTime(Date.now() + ms);
  setVisibility('visible');
}

/** A phone: touch-first pointer. */
export function asPhone(): void {
  vi.stubGlobal('matchMedia', (query: string) => ({ matches: query.includes('coarse'), media: query }));
}

export async function advance(ms: number): Promise<void> {
  await act(async () => {
    await vi.advanceTimersByTimeAsync(ms);
  });
}

/** Run timers until `done`; returns the fake milliseconds it took (or `limit`). */
export async function timeUntil(done: () => boolean, limit = 90_000, step = 50): Promise<number> {
  let spent = 0;
  while (!done() && spent < limit) {
    await advance(step);
    spent += step;
  }
  return spent;
}

export async function mountSocket(server: ServerConfig): Promise<{ socket: () => MahcodeSocket; unmount: () => void }> {
  (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  let current: MahcodeSocket | null = null;
  function Probe() {
    current = useWorkspaceSocket(server);
    return null;
  }
  const root = createRoot(document.createElement('div'));
  await act(async () => root.render(createElement(Probe)));
  return {
    socket: () => current!,
    unmount: () => act(() => root.unmount()),
  };
}

/** Browser WebSocket stand-in for direct servers. */
export class FakeDirectSocket {
  static instances: FakeDirectSocket[] = [];
  /** While true, new sockets hang: no open, no close. */
  static down = false;
  /** Upgrade latency of a healthy network. */
  static readonly LATENCY_MS = 100;
  readyState = 0;
  sent: string[] = [];
  closed = false;
  cut: boolean;
  onopen: (() => void) | null = null;
  onclose: (() => void) | null = null;
  onerror: (() => void) | null = null;
  onmessage: ((event: { data: unknown }) => void) | null = null;

  constructor(readonly url: string) {
    this.cut = FakeDirectSocket.down;
    FakeDirectSocket.instances.push(this);
    setTimeout(() => {
      if (this.cut || this.closed) return;
      this.readyState = 1;
      this.onopen?.();
    }, FakeDirectSocket.LATENCY_MS);
  }
  send(data: string): void {
    this.sent.push(data);
    if (this.cut || !data.includes('"ping"')) return;
    setTimeout(() => this.onmessage?.({ data: '{"kind":"pong"}' }), FakeDirectSocket.LATENCY_MS);
  }
  close(): void {
    this.readyState = 3;
    this.closed = true;
  }

  static reset(): void {
    FakeDirectSocket.instances = [];
    FakeDirectSocket.down = false;
  }
  static cutAll(): void {
    for (const socket of FakeDirectSocket.instances) socket.cut = true;
  }
}
