import { clsx } from 'clsx';
import { useSyncExternalStore } from 'react';
import { createPortal } from 'react-dom';

// Minimal global toast queue: `toast('Copied')` from anywhere, render one
// <Toaster /> near the app root.

export type ToastTone = 'info' | 'error';

export interface ToastAction {
  label: string;
  onClick: () => void;
}

interface ToastItem {
  id: number;
  text: string;
  tone: ToastTone;
  action?: ToastAction;
}

let items: ToastItem[] = [];
let nextId = 1;
const listeners = new Set<() => void>();

function emit() {
  for (const listener of listeners) listener();
}

export function toast(text: string, tone: ToastTone = 'info', durationMs = 3500, action?: ToastAction): void {
  const item: ToastItem = { id: nextId++, text, tone, action };
  items = [...items.slice(-2), item];
  emit();
  setTimeout(() => {
    items = items.filter((t) => t.id !== item.id);
    emit();
  }, durationMs);
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

export function Toaster() {
  const current = useSyncExternalStore(subscribe, () => items);
  if (current.length === 0) return null;
  return createPortal(
    <div
      className="pointer-events-none fixed inset-x-0 bottom-0 z-modal flex flex-col items-center gap-2 px-4 pb-[calc(var(--safe-bottom)+16px)]"
      role="status"
      aria-live="polite"
    >
      {current.map((t) => (
        <div
          key={t.id}
          className={clsx(
            'pointer-events-auto flex max-w-sm items-center gap-3 rounded-lg bg-panel px-3.5 py-2 text-sm shadow-floating ring-1',
            t.tone === 'error' ? 'text-danger ring-danger/35' : 'text-fg ring-fg/[0.1]',
          )}
        >
          <span className="min-w-0 flex-1">{t.text}</span>
          {t.action ? (
            <button
              type="button"
              onClick={() => {
                t.action?.onClick();
                items = items.filter((x) => x.id !== t.id);
                emit();
              }}
              className="shrink-0 rounded-md bg-accent/15 px-2 py-0.5 text-xs font-medium text-accent transition-colors hover:bg-accent/25"
            >
              {t.action.label}
            </button>
          ) : null}
        </div>
      ))}
    </div>,
    document.body,
  );
}
