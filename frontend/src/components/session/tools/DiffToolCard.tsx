import { clsx } from 'clsx';
import { Braces, ChevronRight, FileDiff, FilePen, FilePlus } from 'lucide-react';
import { useState } from 'react';
import { prettyJson } from '../../../lib/format';
import type { ToolCard as ToolCardState } from '../../../session/state';
import { DiffView } from './DiffView';
import { shortPath, type DiffVerb, type FileDiffModel, type ToolDiff } from './fileChanges';
import { OutputSection, Section, StatusIcon } from './parts';

/** Edit/write/patch cards open by default, like the TUI which always shows the diff block. */
export const DIFF_CARD_DEFAULT_OPEN = true;

const ICONS: Record<DiffVerb, typeof FilePen> = { Edit: FilePen, Write: FilePlus, Patch: FileDiff };

const STATUS_LABEL: Record<string, string> = { added: 'new', deleted: 'deleted', renamed: 'renamed' };

export function DiffStatsBadge({ added, removed }: { added: number; removed: number }) {
  return (
    <span className="shrink-0 font-mono text-xs tabular-nums" aria-label={`${added} added, ${removed} removed`}>
      <span className="text-success">+{added}</span> <span className="text-danger">−{removed}</span>
    </span>
  );
}

function headerPath(diff: ToolDiff): string {
  if (diff.files.length === 1) return diff.files[0]!.path;
  return `${diff.files.length} files`;
}

export function DiffToolCard({ card, diff }: { card: ToolCardState; diff: ToolDiff }) {
  const [open, setOpen] = useState(DIFF_CARD_DEFAULT_OPEN);
  const [raw, setRaw] = useState(false);
  const Icon = ICONS[diff.verb];
  const path = headerPath(diff);
  const multi = diff.files.length > 1;

  return (
    <div data-call-id={card.callId} className={clsx('my-1.5 scroll-mt-6 overflow-hidden rounded-lg border bg-chat-code-surface', card.isError ? 'border-danger/40' : 'border-border')}>
      <button
        type="button"
        onClick={() => setOpen((v) => !v)}
        aria-expanded={open}
        title={path}
        className="flex min-h-[44px] w-full items-center gap-2 px-3 py-2 text-left hover:bg-raised/60"
      >
        <StatusIcon card={card} />
        <Icon className={clsx('h-4 w-4 shrink-0', card.isError ? 'text-danger' : 'text-muted')} />
        <span className={clsx('shrink-0 text-[13px] font-medium', card.isError && 'text-danger')}>{diff.verb}</span>
        <span className="min-w-0 flex-1 truncate font-mono text-xs text-muted">{multi ? path : shortPath(path)}</span>
        {diff.replaceAll && <span className="hidden shrink-0 rounded bg-raised px-1.5 py-0.5 text-[11px] text-muted sm:inline">all</span>}
        <DiffStatsBadge added={diff.stats.added} removed={diff.stats.removed} />
        <ChevronRight className={clsx('h-4 w-4 shrink-0 text-faint transition-transform', open && 'rotate-90')} />
      </button>

      {open && (
        <div className="space-y-2.5 border-t border-border px-3 py-3">
          {card.isError && card.output !== null && <OutputSection output={card.output} isError label="Failed" />}
          {diff.files.map((file, i) => (
            <FileBlock key={`${file.path}-${i}`} file={file} showHeader={multi} dimmed={card.isError} />
          ))}
          <div className="flex items-center justify-end gap-3">
            {!card.isError && card.output && <span className="min-w-0 flex-1 truncate text-xs text-faint">{card.output}</span>}
            <button
              type="button"
              onClick={() => setRaw((v) => !v)}
              aria-pressed={raw}
              className="inline-flex min-h-[32px] shrink-0 items-center gap-1 rounded px-2 text-xs text-muted hover:bg-raised hover:text-fg"
            >
              <Braces className="h-3.5 w-3.5" />
              {raw ? 'Hide raw' : 'Raw'}
            </button>
          </div>
          {raw && <Section label="Arguments">{prettyJson(card.args)}</Section>}
        </div>
      )}
    </div>
  );
}

function FileBlock({ file, showHeader, dimmed }: { file: FileDiffModel; showHeader: boolean; dimmed: boolean }) {
  return (
    <div>
      {showHeader && (
        <div className="mb-1 flex items-center gap-2 font-mono text-xs">
          <span className="min-w-0 flex-1 truncate text-fg" title={file.path}>
            {file.path || '(unknown file)'}
          </span>
          {STATUS_LABEL[file.status] && <span className="shrink-0 text-faint">{STATUS_LABEL[file.status]}</span>}
          <DiffStatsBadge added={file.stats.added} removed={file.stats.removed} />
        </div>
      )}
      <DiffView file={file} dimmed={dimmed} />
    </div>
  );
}
