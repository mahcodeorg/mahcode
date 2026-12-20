import { CornerDownRight, ListEnd, Pencil, X } from 'lucide-react';

export interface QueuedMessageItem {
  key: string;
  text: string;
}

export interface QueuedMessagesProps {
  items: QueuedMessageItem[];
  onSteer?: (key: string) => void;
  onEdit?: (key: string, text: string) => void;
  onRemove?: (key: string) => void;
  disabled?: boolean;
}

/**
 * Queued follow-up message cards rendered above the composer while a turn runs (§6.5).
 * Backed by the reducer's `queued` user items and `steer` / `dequeue` actions.
 */
export function QueuedMessages({
  items,
  onSteer,
  onEdit,
  onRemove,
  disabled = false,
}: QueuedMessagesProps) {
  if (items.length === 0) return null;

  return (
    <div data-testid="queued-messages" className="mx-auto mb-2 w-full max-w-[46rem] space-y-1.5">
      {items.map((item) => (
        <div
          key={item.key}
          data-queued-key={item.key}
          className="flex items-center gap-2 rounded-xl border border-border bg-surface px-3 py-2 text-xs shadow-xs"
        >
          <ListEnd className="h-3.5 w-3.5 shrink-0 text-faint" aria-hidden />
          <span className="min-w-0 flex-1 truncate text-fg">{item.text}</span>
          <div className="flex shrink-0 items-center gap-1">
            {onSteer && (
              <button
                type="button"
                disabled={disabled}
                onClick={() => onSteer(item.key)}
                className="inline-flex items-center gap-1 rounded-md px-2 py-1 text-[11px] font-medium text-muted transition-colors hover:bg-raised hover:text-fg disabled:opacity-40"
              >
                <CornerDownRight className="h-3 w-3" aria-hidden />
                <span>Steer now</span>
              </button>
            )}
            {onEdit && (
              <button
                type="button"
                disabled={disabled}
                onClick={() => onEdit(item.key, item.text)}
                aria-label="Edit queued message"
                title="Edit"
                className="inline-flex items-center gap-1 rounded-md px-1.5 py-1 text-[11px] font-medium text-muted transition-colors hover:bg-raised hover:text-fg disabled:opacity-40"
              >
                <Pencil className="h-3 w-3" aria-hidden />
                <span className="hidden sm:inline">Edit</span>
              </button>
            )}
            {onRemove && (
              <button
                type="button"
                disabled={disabled}
                onClick={() => onRemove(item.key)}
                aria-label="Remove queued message"
                title="Remove"
                className="inline-flex items-center justify-center rounded-md p-1 text-faint transition-colors hover:bg-raised hover:text-danger disabled:opacity-40"
              >
                <X className="h-3.5 w-3.5" aria-hidden />
              </button>
            )}
          </div>
        </div>
      ))}
    </div>
  );
}
