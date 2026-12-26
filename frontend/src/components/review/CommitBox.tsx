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
  onChange: (message: string) => void;
  onSubmit: () => void;
  onDraft?: () => void;
}

/** Commit message composer + Draft/Commit actions at the bottom of the Changes tab (§7). */
export function CommitBox({
  message,
  stagedCount,
  committing = false,
  drafting = false,
  error = null,
  onChange,
  onSubmit,
  onDraft,
}: CommitBoxProps) {
  const canSubmit = canSubmitCommit(message, stagedCount, committing || drafting);

  const handleKeyDown = (event: KeyboardEvent<HTMLTextAreaElement>) => {
    if ((event.metaKey || event.ctrlKey) && event.key === 'Enter') {
      event.preventDefault();
      if (canSubmit) onSubmit();
    }
  };

  return (
    <div
      data-testid="commit-box"
      className="shrink-0 border-t border-neutral-200 bg-neutral-50/70 p-2.5 dark:border-white/[0.07] dark:bg-[#1e1e1e]"
    >
      {error ? (
        <div
          role="alert"
          data-testid="commit-error"
          className="mb-2 rounded-md border border-red-300 bg-red-50 px-2.5 py-1.5 text-[12px] text-red-700 dark:border-red-500/30 dark:bg-red-950/40 dark:text-red-300"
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
        placeholder={stagedCount > 0 ? 'Commit message (⌘Enter to commit)' : 'Stage changes to commit'}
        aria-label="Commit message"
        className="w-full resize-none rounded-md border border-neutral-200 bg-white px-2.5 py-1.5 text-[13px] text-neutral-900 placeholder:text-neutral-400 focus:border-neutral-400 focus:outline-none disabled:opacity-50 dark:border-white/15 dark:bg-[#262626] dark:text-neutral-100 dark:placeholder:text-neutral-500"
      />

      <div className="mt-2 flex items-center justify-between gap-2">
        {onDraft ? (
          <button
            type="button"
            disabled={stagedCount === 0 || drafting || committing}
            onClick={onDraft}
            title="Draft commit message from staged diff"
            className="inline-flex h-7 items-center gap-1.5 rounded-md border border-neutral-200 bg-white px-2.5 text-[12px] font-medium text-neutral-700 transition-colors hover:bg-neutral-100 disabled:cursor-not-allowed disabled:opacity-40 dark:border-white/15 dark:bg-[#262626] dark:text-neutral-200 dark:hover:bg-white/10"
          >
            <Sparkles size={13} />
            <span>{drafting ? 'Drafting…' : 'Draft message'}</span>
          </button>
        ) : (
          <span />
        )}

        <button
          type="button"
          disabled={!canSubmit}
          onClick={onSubmit}
          className="inline-flex h-7 items-center rounded-md bg-accent px-3 text-[12px] font-medium text-accent-fg transition-colors hover:bg-accent/90 disabled:cursor-not-allowed disabled:opacity-40"
        >
          {committing ? 'Committing…' : 'Commit'}
        </button>
      </div>
    </div>
  );
}
