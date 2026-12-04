import { clsx } from 'clsx';
import { Check, ChevronRight, Minus, X } from 'lucide-react';
import { useState } from 'react';
import { prettyJson } from '../../../lib/format';
import { toolPreviewPath } from '../../../lib/imagePaths';
import type { ToolCard as ToolCardState } from '../../../session/state';
import { CopyButton } from '../../ui/CopyButton';
import { Spinner } from '../../ui/primitives';
import { ToolImagePreview } from '../ImagePreviews';
import { ProcessChip } from '../processes/ProcessChip';
import { quietLabel } from './labels';
import { OutputSection, Section } from './parts';

/** Tiny status glyph: spinner while running, faint check when done, red × on error. */
export function QuietGlyph({ card }: { card: ToolCardState }) {
  if (!card.completed) return <Spinner className="h-3 w-3 text-muted" />;
  if (card.isError) return <X className="h-3 w-3 shrink-0 text-danger" aria-label="failed" />;
  if (card.interrupted) return <Minus className="h-3 w-3 shrink-0 text-faint" aria-label="interrupted" />;
  return <Check className="h-3 w-3 shrink-0 text-faint" aria-label="done" />;
}

/**
 * Low-value tool calls (read, glob, grep, shell, web, todo…) as a single muted
 * 12px line, like the "Thought" row. Click expands the arguments and output.
 */
export function QuietToolRow({
  card,
  command,
  defaultOpen = false,
}: {
  card: ToolCardState;
  command: string | null;
  defaultOpen?: boolean;
}) {
  const [open, setOpen] = useState(defaultOpen);
  const label = quietLabel(card.name, card.args, !card.completed);
  const previewPath = card.completed && !card.isError ? toolPreviewPath(card.name, card.output) : null;

  return (
    <div className="quiet-tool" data-tool={card.name}>
      <div className="group/quiet flex max-w-full items-center gap-1.5">
        <button
          type="button"
          onClick={() => setOpen((v) => !v)}
          aria-expanded={open}
          title={card.name}
          className={clsx(
            'group flex min-h-[24px] min-w-0 flex-1 items-center gap-1.5 rounded px-1 py-0.5 text-left text-xs leading-5 touch:min-h-[32px]',
            card.isError ? 'bg-danger/5 text-danger hover:bg-danger/10' : 'text-muted hover:text-fg',
          )}
        >
          <span className="flex w-3.5 shrink-0 justify-center">
            <QuietGlyph card={card} />
          </span>
          <span className="shrink-0 font-medium">{label.verb}</span>
          {label.subject && (
            <span className={clsx('min-w-0 truncate', label.mono && 'font-mono text-[11.5px]', !card.isError && 'text-faint group-hover:text-muted')}>
              {label.subject}
            </span>
          )}
          {card.completed && card.isError && (
            <span className="shrink-0 rounded bg-danger/15 px-1.5 py-0.5 text-[10px] font-medium leading-none text-danger">
              Failed
            </span>
          )}
          <ChevronRight
            className={clsx(
              'h-3 w-3 shrink-0 text-faint opacity-0 transition group-hover:opacity-100 group-focus-visible:opacity-100',
              open && 'rotate-90 opacity-100',
            )}
            aria-hidden
          />
        </button>
        {command !== null && command.length > 0 && (
          <CopyButton
            text={command}
            label="Copy command"
            className="shrink-0 can-hover:opacity-0 can-hover:group-hover/quiet:opacity-100 can-hover:group-focus-within/quiet:opacity-100 can-hover:focus-visible:opacity-100"
          />
        )}
        <ProcessChip callId={card.callId} />
      </div>
      {previewPath && <ToolImagePreview path={previewPath} className="mb-2 ml-5 mt-1" />}
      {open && (
        <div className="mb-2 ml-[7px] mt-1 space-y-2.5 border-l-2 border-border pl-4">
          {command !== null ? (
            <Section label="Command" copyValue={command}>{`$ ${command}`}</Section>
          ) : (
            <Section label={`${card.name} arguments`}>{prettyJson(card.args)}</Section>
          )}
          {card.output !== null && <OutputSection output={card.output} isError={card.isError} />}
          {card.output === null && !card.completed && <p className="text-xs text-faint">Running…</p>}
          {card.output === null && card.completed && card.interrupted && (
            <p className="text-xs text-faint">Interrupted: the turn ended before this call reported a result.</p>
          )}
        </div>
      )}
    </div>
  );
}
