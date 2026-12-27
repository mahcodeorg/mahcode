import { Sparkles } from 'lucide-react';
import type { KeyboardEvent } from 'react';
import { canSubmitCommit } from './changesModel';
import { ErrorText } from '../ui/ErrorText';

export interface CommitBoxProps {
  message: string;
  stagedCount: number;
  committing?: boolean;
  drafting?: boolean;
  error?: string | null;
  isMac?: boolean;
  onChange: (message: string) => void;
  onSubmit: () => void;
  onDraft?: () => void;
}

const DEFAULT_IS_MAC =
  typeof navigator !== 'undefined' && /Mac|iPhone|iPad/i.test(navigator.platform ?? '');

/** Returns the platform-appropriate commit shortcut hint. */
export function commitShortcutHint(isMac = DEFAULT_IS_MAC): string {
  return isMac ? '⌘Enter' : 'Ctrl+Enter';
}

/** Commit message composer + Draft/Commit actions at the bottom of the Changes tab (§7). */
export function CommitBox({
  message,
  stagedCount,
  committing = false,
  drafting = false,
  error = null,
  isMac = DEFAULT_IS_MAC,
  onChange,
  onSubmit,
  onDraft,
}: CommitBoxProps) {
  const canSubmit = canSubmitCommit(message, stagedCount, committing || drafting);

  const quiet = stagedCount === 0 && message.trim().length === 0 && !error && !drafting && !committing;

  const handleKeyDown = (event: KeyboardEvent<HTMLTextAreaElement>) => {
    if ((event.metaKey || event.ctrlKey) && event.key === 'Enter') {
      event.preventDefault();
      if (canSubmit) onSubmit();
    }
  };

  if (quiet) {
    return (
      <div
        data-testid="commit-box"
        className="flex shrink-0 items-center justify-between gap-2 border-t border-border/60 bg-panel px-3 py-2"
      >
        <span className="truncate text-[12px] text-faint">Stage changes to commit</span>
        <button
          type="button"
          disabled
          className="inline-flex min-h-[44px] shrink-0 items-center rounded-md border border-border/60 bg-fg/[0.03] px-2.5 text-[11px] font-medium text-faint disabled:cursor-not-allowed sm:min-h-[26px]"
        >
          Commit
        </button>
      </div>
    );
  }

  return (
    <div
      data-testid="commit-box"
      className="shrink-0 border-t border-border/60 bg-panel p-2.5"
    >
      {error ? (
        <div
          role="alert"
          data-testid="commit-error"
          className="mb-2 rounded-md border border-danger/30 bg-danger/10 px-2.5 py-1.5 text-[12px] text-danger"
        >
          <ErrorText text={error} />
        </div>
      ) : null}

      <textarea
        rows={3}
        value={message}
        disabled={committing || drafting}
        onChange={(e) => onChange(e.target.value)}
        onKeyDown={handleKeyDown}
        placeholder={
          stagedCount > 0
            ? `Commit message (${commitShortcutHint(isMac)} to commit)`
            : 'Stage changes to commit'
        }
        aria-label="Commit message"
        className="w-full resize-none rounded-lg border border-input-border bg-surface px-2.5 py-2 text-[13px] text-fg placeholder:text-faint transition-colors focus:border-accent/60 focus:outline-none focus:ring-2 focus:ring-accent/15 disabled:opacity-50"
      />

      <div className="mt-2 flex items-center justify-between gap-2">
        {onDraft ? (
          <button
            type="button"
            disabled={stagedCount === 0 || drafting || committing}
            onClick={onDraft}
            title="Draft commit message from staged diff"
            className="inline-flex min-h-[44px] items-center gap-1.5 rounded-md border border-border/70 bg-surface px-2.5 text-[12px] font-medium text-fg transition-colors hover:bg-fg/[0.05] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/35 disabled:cursor-not-allowed disabled:opacity-40 sm:min-h-[28px]"
          >
            <Sparkles size={12} aria-hidden />
            <span>{drafting ? 'Drafting…' : 'Draft message'}</span>
          </button>
        ) : (
          <span />
        )}

        <button
          type="button"
          disabled={!canSubmit}
          onClick={onSubmit}
          className="inline-flex min-h-[44px] items-center rounded-md bg-accent px-3 text-[12px] font-medium text-accent-fg transition-colors hover:bg-accent/90 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/40 disabled:cursor-not-allowed disabled:opacity-40 sm:min-h-[28px]"
        >
          {committing ? 'Committing…' : 'Commit'}
        </button>
      </div>
    </div>
  );
}
