import { clsx } from 'clsx';
import { FitAddon } from '@xterm/addon-fit';
import { WebLinksAddon } from '@xterm/addon-web-links';
import { Terminal } from '@xterm/xterm';
import '@xterm/xterm/css/xterm.css';
import { useEffect, useRef, useState, type MutableRefObject } from 'react';
import { openTerminalSocket } from '../../api/terminals';
import { SOCKET_OPEN, type Transport, type VirtualSocket } from '../../api/transport';
import { onWake, quickRetryDelay, WAKE_WINDOW_MS } from '../../api/wake';
import { applyModifiers, hasModifiers, type Modifiers } from '../../lib/termKeys';
import { ScrollControls, usePaneScroll } from './ScrollControls';
import { createTerminalHandle, type TerminalHandle } from './terminalHandle';
import { useTouchScroll } from './useTouchScroll';

/** A terminal socket still not open after this long is retried (sooner right after a wake). */
const CONNECT_TIMEOUT_MS = 20_000;
const WAKE_CONNECT_TIMEOUT_MS = 4_000;

/** Debounce for refits on touch devices, where the keyboard animates the viewport. */
const TOUCH_FIT_DEBOUNCE_MS = 120;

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

export function TerminalPane({
  terminalId,
  transport,
  visible,
  mobile = false,
  fontSize = 13,
  modifiersRef,
  onConsumeModifiers,
  handleRef,
  onPinch,
  onExit,
}: {
  terminalId: string;
  transport: Transport;
  visible: boolean;
  /** Touch-first device: touch scrolling, scroll controls, debounced refits. */
  mobile?: boolean;
  fontSize?: number;
  modifiersRef?: MutableRefObject<Modifiers>;
  onConsumeModifiers?: () => void;
  handleRef?: MutableRefObject<TerminalHandle | null>;
  onPinch?: (phase: 'start' | 'move' | 'end', scale: number) => void;
  onExit?: (code: number | null) => void;
}) {
  const containerRef = useRef<HTMLDivElement>(null);
  const fitRef = useRef<FitAddon | null>(null);
  const termRef = useRef<Terminal | null>(null);
  const [term, setTerm] = useState<Terminal | null>(null);
  const scheduleFitRef = useRef<() => void>(() => {});
  const mobileRef = useRef(mobile);
  mobileRef.current = mobile;
  const fontSizeRef = useRef(fontSize);
  fontSizeRef.current = fontSize;
  const socketRef = useRef<VirtualSocket | null>(null);
  const visibleRef = useRef(visible);
  visibleRef.current = visible;
  const onExitRef = useRef(onExit);
  onExitRef.current = onExit;
  const onConsumeModifiersRef = useRef(onConsumeModifiers);
  onConsumeModifiersRef.current = onConsumeModifiers;

  useEffect(() => {
    const container = containerRef.current;
    if (!container) return;

    const term = new Terminal({
      allowTransparency: true,
      theme: TERMINAL_THEME,
      fontFamily: '"JetBrains Mono", ui-monospace, SFMono-Regular, Menlo, Consolas, monospace',
      fontSize: fontSizeRef.current,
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
    setTerm(term);

    let fitTimer: ReturnType<typeof setTimeout> | null = null;
    let fitFrame = 0;
    const fitNow = () => {
      if (!visibleRef.current) return;
      if (container.clientWidth > 0 && container.clientHeight > 0) fitAddon.fit();
    };
    // Coalesce refits (each one may resize the PTY): per frame on desktop,
    // debounced on touch while the on-screen keyboard animates the viewport.
    const scheduleFit = () => {
      if (mobileRef.current) {
        if (fitTimer !== null) clearTimeout(fitTimer);
        fitTimer = setTimeout(() => {
          fitTimer = null;
          fitNow();
        }, TOUCH_FIT_DEBOUNCE_MS);
      } else {
        cancelAnimationFrame(fitFrame);
        fitFrame = requestAnimationFrame(fitNow);
      }
    };
    scheduleFitRef.current = scheduleFit;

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
    let connectTimer: ReturnType<typeof setTimeout> | null = null;
    let quickUntil = 0;

    const clearConnectTimer = () => {
      if (connectTimer !== null) clearTimeout(connectTimer);
      connectTimer = null;
    };

    const scheduleReconnect = () => {
      const delayMs =
        Date.now() < quickUntil ? quickRetryDelay(reconnectAttempt) : Math.min(1000 * 2 ** reconnectAttempt, 10_000);
      reconnectAttempt += 1;
      clearReconnectTimer();
      reconnectTimer = setTimeout(connectSocket, delayMs);
    };

    /** Let go of the socket without waiting for its `onclose`. */
    const dropSocket = () => {
      clearConnectTimer();
      const ws = socketRef.current;
      socketRef.current = null;
      if (!ws) return;
      ws.onopen = null;
      ws.onmessage = null;
      ws.onclose = null;
      ws.onerror = null;
      ws.close();
    };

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
      connectTimer = setTimeout(
        () => {
          dropSocket();
          scheduleReconnect();
        },
        Date.now() < quickUntil ? WAKE_CONNECT_TIMEOUT_MS : CONNECT_TIMEOUT_MS,
      );
      let clearedOnFirstChunk = false;
      const isReconnect = hasConnectedOnce;

      ws.onopen = () => {
        if (socketRef.current !== ws || disposed) return;
        clearConnectTimer();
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
        clearConnectTimer();
        if (disposed || exited) return;
        scheduleReconnect();
      };
    };

    connectSocket();

    // The server replays the scrollback, so replacing a socket loses nothing.
    const offWake = onWake(({ replace }) => {
      // After the session socket has dealt with the shared transport.
      queueMicrotask(() => {
        if (disposed || exited) return;
        quickUntil = Date.now() + WAKE_WINDOW_MS;
        if (socketRef.current?.readyState === SOCKET_OPEN && !replace) return;
        dropSocket();
        reconnectAttempt = 0;
        connectSocket();
      });
    });

    const dataDisposable = term.onData((data) => {
      const mods = modifiersRef?.current;
      // Sticky modifiers apply to (and are consumed by) one typed character;
      // longer data (paste, autocorrect, terminal query replies) passes through.
      if (mods && hasModifiers(mods) && Array.from(data).length === 1) {
        onConsumeModifiersRef.current?.();
        sendRaw(applyModifiers(data, mods));
        return;
      }
      sendRaw(data);
    });

    const resizeDisposable = term.onResize(({ cols, rows }) => {
      sendResize(cols, rows);
    });

    const observer = new ResizeObserver(scheduleFit);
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
      if (fitTimer !== null) clearTimeout(fitTimer);
      cancelAnimationFrame(fitFrame);
      scheduleFitRef.current = () => {};
      offWake();
      observer.disconnect();
      dataDisposable.dispose();
      resizeDisposable.dispose();
      dropSocket();
      term.dispose();
      termRef.current = null;
      fitRef.current = null;
      setTerm(null);
    };
  }, [terminalId, transport, modifiersRef]);

  useEffect(() => {
    if (!term || term.options.fontSize === fontSize) return;
    term.options.fontSize = fontSize;
    scheduleFitRef.current();
  }, [term, fontSize]);

  useEffect(() => {
    if (!visible) return;
    if (handleRef) {
      const send = (data: string) => {
        const ws = socketRef.current;
        if (ws && ws.readyState === SOCKET_OPEN) {
          try {
            ws.send(data);
          } catch {
            // Ignore transient send error.
          }
        }
      };
      handleRef.current = createTerminalHandle(() => termRef.current, send);
    }
    const frame = requestAnimationFrame(() => {
      const container = containerRef.current;
      if (container && container.clientWidth > 0 && container.clientHeight > 0) {
        fitRef.current?.fit();
      }
      termRef.current?.focus();
    });
    return () => cancelAnimationFrame(frame);
  }, [visible, handleRef]);

  useTouchScroll(containerRef, {
    enabled: mobile && visible,
    getTerm: () => termRef.current,
    onTap: () => termRef.current?.focus(),
    onPinch,
  });
  const scroll = usePaneScroll(term, mobile && visible);

  return (
    <div
      data-no-drawer-swipe
      onPointerDown={(e) => {
        // On touch, focusing here would pop the keyboard at the start of every
        // scroll drag; useTouchScroll focuses on a real tap instead.
        if (e.pointerType !== 'touch') termRef.current?.focus();
      }}
      className={clsx(
        'absolute inset-0 bg-transparent p-1.5',
        visible ? 'visible z-10' : 'pointer-events-none invisible z-0',
      )}
    >
      <div ref={containerRef} className={clsx('h-full w-full', mobile && 'touch-none overscroll-none')} />
      {mobile && visible && (
        <ScrollControls
          {...scroll}
          onTop={() => termRef.current?.scrollToTop()}
          onBottom={() => termRef.current?.scrollToBottom()}
        />
      )}
    </div>
  );
}
