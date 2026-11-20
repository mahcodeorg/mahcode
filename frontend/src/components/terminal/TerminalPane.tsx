import { clsx } from 'clsx';
import { FitAddon } from '@xterm/addon-fit';
import { WebLinksAddon } from '@xterm/addon-web-links';
import { Terminal } from '@xterm/xterm';
import '@xterm/xterm/css/xterm.css';
import { useEffect, useRef, type MutableRefObject } from 'react';
import { openTerminalSocket } from '../../api/terminals';
import { SOCKET_OPEN, type Transport, type VirtualSocket } from '../../api/transport';

const TERMINAL_THEME = {
  background: 'rgba(0, 0, 0, 0)',
  foreground: '#f4f5f8',
  cursor: '#8b80ff',
  cursorAccent: '#000000',
  selectionBackground: 'rgba(139, 128, 255, 0.28)',
  black: '#1a1c21',
  red: '#f46262',
  green: '#3ec882',
  yellow: '#e6aa3c',
  blue: '#7fb3ff',
  magenta: '#d19bf7',
  cyan: '#67d4e8',
  white: '#e2e4ea',
  brightBlack: '#70747e',
  brightRed: '#ff8585',
  brightGreen: '#68dfa0',
  brightYellow: '#f2c166',
  brightBlue: '#9ec5ff',
  brightMagenta: '#e2bdfa',
  brightCyan: '#8be4f4',
  brightWhite: '#ffffff',
};

/** Converts a single ASCII character to its Ctrl+<char> control code when sticky Ctrl is active. */
function applyStickyCtrl(data: string): string {
  if (data.length !== 1) return data;
  const code = data.charCodeAt(0);
  if (code >= 64 && code <= 95) return String.fromCharCode(code - 64);
  if (code >= 97 && code <= 122) return String.fromCharCode(code - 96);
  return data;
}

export function TerminalPane({
  terminalId,
  transport,
  visible,
  ctrlStickyRef,
  onConsumeCtrl,
  sendInputRef,
  onExit,
}: {
  terminalId: string;
  transport: Transport;
  visible: boolean;
  ctrlStickyRef?: MutableRefObject<boolean>;
  onConsumeCtrl?: () => void;
  sendInputRef?: MutableRefObject<((data: string) => void) | null>;
  onExit?: (code: number | null) => void;
}) {
  const containerRef = useRef<HTMLDivElement>(null);
  const fitRef = useRef<FitAddon | null>(null);
  const termRef = useRef<Terminal | null>(null);
  const socketRef = useRef<VirtualSocket | null>(null);
  const visibleRef = useRef(visible);
  visibleRef.current = visible;
  const onExitRef = useRef(onExit);
  onExitRef.current = onExit;
  const onConsumeCtrlRef = useRef(onConsumeCtrl);
  onConsumeCtrlRef.current = onConsumeCtrl;

  useEffect(() => {
    const container = containerRef.current;
    if (!container) return;

    const term = new Terminal({
      allowTransparency: true,
      theme: TERMINAL_THEME,
      fontFamily: '"JetBrains Mono", ui-monospace, SFMono-Regular, Menlo, Consolas, monospace',
      fontSize: 13,
      lineHeight: 1.35,
      cursorBlink: true,
      scrollback: 5000,
    });
    const fitAddon = new FitAddon();
    const webLinksAddon = new WebLinksAddon();
    term.loadAddon(fitAddon);
    term.loadAddon(webLinksAddon);
    term.open(container);

    termRef.current = term;
    fitRef.current = fitAddon;

    const sendRaw = (data: string) => {
      const ws = socketRef.current;
      if (ws && ws.readyState === SOCKET_OPEN) {
        try {
          ws.send(data);
        } catch {
          // Socket may have dropped mid-send; reconnect loop handles recovery.
        }
      }
    };

    const sendResize = (cols: number, rows: number) => {
      const ws = socketRef.current;
      if (ws && ws.readyState === SOCKET_OPEN) {
        try {
          ws.send(JSON.stringify({ type: 'resize', cols, rows }));
        } catch {
          // Ignore transient send failure on closing socket.
        }
      }
    };

    let disposed = false;
    let exited = false;
    let hasConnectedOnce = false;
    let reconnectAttempt = 0;
    let reconnectTimer: ReturnType<typeof setTimeout> | null = null;

    const clearReconnectTimer = () => {
      if (reconnectTimer !== null) {
        clearTimeout(reconnectTimer);
        reconnectTimer = null;
      }
    };

    const connectSocket = () => {
      if (disposed || exited || socketRef.current) return;
      clearReconnectTimer();

      const ws = openTerminalSocket(transport, terminalId);
      if ('binaryType' in ws) {
        (ws as unknown as WebSocket).binaryType = 'arraybuffer';
      }
      socketRef.current = ws;
      let clearedOnFirstChunk = false;
      const isReconnect = hasConnectedOnce;

      ws.onopen = () => {
        if (socketRef.current !== ws || disposed) return;
        hasConnectedOnce = true;
        reconnectAttempt = 0;
        if (container.clientWidth > 0 && container.clientHeight > 0) {
          fitAddon.fit();
        }
        sendResize(term.cols, term.rows);
      };

      ws.onmessage = (event) => {
        if (socketRef.current !== ws || disposed) return;
        if (isReconnect && !clearedOnFirstChunk) {
          clearedOnFirstChunk = true;
          term.reset();
        }
        const payload = event.data;
        if (payload instanceof ArrayBuffer) {
          term.write(new Uint8Array(payload));
        } else if (payload instanceof Uint8Array) {
          term.write(payload);
        } else if (typeof Blob !== 'undefined' && payload instanceof Blob) {
          void payload.arrayBuffer().then((buf) => term.write(new Uint8Array(buf)));
        } else if (typeof payload === 'string') {
          if (payload.startsWith('{')) {
            try {
              const msg = JSON.parse(payload) as { type?: string; code?: number | null; message?: string };
              if (msg.type === 'exit') {
                exited = true;
                onExitRef.current?.(msg.code ?? null);
                term.write(`\r\n\x1b[90m[Process exited${msg.code !== undefined && msg.code !== null ? ` (${msg.code})` : ''}]\x1b[0m\r\n`);
                return;
              }
              if (msg.type === 'error' && msg.message) {
                term.write(`\r\n\x1b[31m${msg.message}\x1b[0m\r\n`);
                return;
              }
            } catch {
              // Fall through to writing plain string output.
            }
          }
          term.write(payload);
        }
      };

      ws.onclose = () => {
        if (socketRef.current !== ws) return;
        socketRef.current = null;
        if (disposed || exited) return;
        const delayMs = Math.min(1000 * 2 ** reconnectAttempt, 10_000);
        reconnectAttempt += 1;
        clearReconnectTimer();
        reconnectTimer = setTimeout(connectSocket, delayMs);
      };
    };

    connectSocket();

    const onWake = () => {
      if (document.visibilityState === 'hidden') return;
      if (!socketRef.current && !disposed && !exited) {
        reconnectAttempt = 0;
        connectSocket();
      }
    };
    document.addEventListener('visibilitychange', onWake);
    window.addEventListener('online', onWake);

    const dataDisposable = term.onData((data) => {
      if (ctrlStickyRef?.current) {
        const mapped = applyStickyCtrl(data);
        onConsumeCtrlRef.current?.();
        sendRaw(mapped);
        return;
      }
      sendRaw(data);
    });

    const resizeDisposable = term.onResize(({ cols, rows }) => {
      sendResize(cols, rows);
    });

    const observer = new ResizeObserver(() => {
      if (!visibleRef.current) return;
      if (container.clientWidth > 0 && container.clientHeight > 0) {
        fitAddon.fit();
      }
    });
    observer.observe(container);

    if (visibleRef.current && container.clientWidth > 0 && container.clientHeight > 0) {
      requestAnimationFrame(() => {
        fitAddon.fit();
        term.focus();
      });
    }

    return () => {
      disposed = true;
      clearReconnectTimer();
      document.removeEventListener('visibilitychange', onWake);
      window.removeEventListener('online', onWake);
      observer.disconnect();
      dataDisposable.dispose();
      resizeDisposable.dispose();
      const ws = socketRef.current;
      socketRef.current = null;
      if (ws) {
        ws.onopen = null;
        ws.onmessage = null;
        ws.onclose = null;
        ws.onerror = null;
        ws.close();
      }
      term.dispose();
      termRef.current = null;
      fitRef.current = null;
    };
  }, [terminalId, transport, ctrlStickyRef]);

  useEffect(() => {
    if (!visible) return;
    if (sendInputRef) {
      sendInputRef.current = (data: string) => {
        const ws = socketRef.current;
        if (ws && ws.readyState === SOCKET_OPEN) {
          try {
            ws.send(data);
          } catch {
            // Ignore transient send error.
          }
        }
        termRef.current?.focus();
      };
    }
    const frame = requestAnimationFrame(() => {
      const container = containerRef.current;
      if (container && container.clientWidth > 0 && container.clientHeight > 0) {
        fitRef.current?.fit();
      }
      termRef.current?.focus();
    });
    return () => cancelAnimationFrame(frame);
  }, [visible, sendInputRef]);

  return (
    <div
      onPointerDown={() => termRef.current?.focus()}
      className={clsx(
        'absolute inset-0 bg-transparent p-1.5',
        visible ? 'visible z-10' : 'pointer-events-none invisible z-0',
      )}
    >
      <div ref={containerRef} className="h-full w-full" />
    </div>
  );
}
