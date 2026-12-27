import { useEffect, useState } from 'react';
import { MahcodeLogo } from '../ui/MahcodeLogo';

interface MahcodeWindowBridge {
  platform: 'windows';
  maximized?: boolean;
  drag: () => void;
  minimize: () => void;
  toggleMaximize: () => void;
  close: () => void;
}

declare global {
  interface Window {
    __mahcodeWindow?: MahcodeWindowBridge;
  }
}

/**
 * Integrated Windows 11 title bar shown only inside the native WebView2 app
 * (`mahcode-launcher.exe`). Hidden in normal browsers, macOS, and Linux.
 */
export function WindowsTitleBar() {
  const bridge = typeof window !== 'undefined' ? window.__mahcodeWindow : undefined;
  const [maximized, setMaximized] = useState(Boolean(bridge?.maximized));

  useEffect(() => {
    if (!bridge || bridge.platform !== 'windows') return;
    const onState = (event: Event) => {
      const detail = (event as CustomEvent<{ maximized?: boolean }>).detail;
      if (typeof detail?.maximized === 'boolean') setMaximized(detail.maximized);
    };
    window.addEventListener('mahcode:window-state', onState);
    return () => window.removeEventListener('mahcode:window-state', onState);
  }, [bridge]);

  if (!bridge || bridge.platform !== 'windows') return null;

  return (
    <div
      data-win-titlebar
      className="flex h-[34px] shrink-0 select-none items-center border-b border-border/50 bg-shell pl-3 text-fg"
    >
      <div
        className="flex h-full min-w-0 flex-1 items-center gap-2"
        onMouseDown={(e) => {
          if (e.button === 0 && e.detail === 1) bridge.drag();
        }}
        onDoubleClick={() => bridge.toggleMaximize()}
      >
        <MahcodeLogo size={16} />
        <span className="truncate text-xs font-medium tracking-tight text-muted">mahcode</span>
      </div>

      <div className="flex h-full shrink-0 items-stretch">
        <button
          type="button"
          aria-label="Minimize"
          onClick={() => bridge.minimize()}
          className="inline-flex h-full w-11 items-center justify-center text-muted transition-colors hover:bg-fg/10 hover:text-fg"
        >
          <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden>
            <path d="M1 5h8" stroke="currentColor" strokeWidth="1" />
          </svg>
        </button>
        <button
          type="button"
          aria-label={maximized ? 'Restore' : 'Maximize'}
          onClick={() => bridge.toggleMaximize()}
          className="inline-flex h-full w-11 items-center justify-center text-muted transition-colors hover:bg-fg/10 hover:text-fg"
        >
          {maximized ? (
            <svg width="10" height="10" viewBox="0 0 10 10" fill="none" aria-hidden>
              <rect x="1.5" y="3" width="5.5" height="5.5" stroke="currentColor" strokeWidth="1" />
              <path d="M3 3V1.5h5.5V7H7" stroke="currentColor" strokeWidth="1" />
            </svg>
          ) : (
            <svg width="10" height="10" viewBox="0 0 10 10" fill="none" aria-hidden>
              <rect x="1.5" y="1.5" width="7" height="7" stroke="currentColor" strokeWidth="1" />
            </svg>
          )}
        </button>
        <button
          type="button"
          aria-label="Close"
          onClick={() => bridge.close()}
          className="inline-flex h-full w-11 items-center justify-center text-muted transition-colors hover:bg-[#e81123] hover:text-white"
        >
          <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden>
            <path d="M1.5 1.5l7 7M8.5 1.5l-7 7" stroke="currentColor" strokeWidth="1.1" />
          </svg>
        </button>
      </div>
    </div>
  );
}
