import { clsx } from 'clsx';
import { useSyncExternalStore } from 'react';
import { createPortal } from 'react-dom';

// Minimal global toast queue: `toast('Copied')` from anywhere, render one
// <Toaster /> near the app root.

export type ToastTone = 'info' | 'error';

interface ToastItem {
  id: number;
  text: string;
  tone: ToastTone;
}

let items: ToastItem[] = [];
let nextId = 1;
const listeners = new Set<() => void>();

function emit() {
  for (const listener of listeners) listener();
}

export function toast(text: string, tone: ToastTone = 'info', durationMs = 3500): void {
  const item = { id: nextId++, text, tone };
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
            'pointer-events-auto max-w-sm rounded-lg border px-3 py-2 text-sm shadow-lg shadow-black/30',
            t.tone === 'error' ? 'border-danger/40 bg-surface text-danger' : 'border-border bg-surface text-fg',
          )}
        >
          {t.text}
        </div>
      ))}
    </div>,
    document.body,
  );
}
