import { clsx } from 'clsx';
import {
  Bot,
  ChevronRight,
  Eye,
  Folder,
  Globe,
  ListChecks,
  Pencil,
  Plug,
  Search,
  SquareTerminal,
  Wrench,
} from 'lucide-react';
import { useState } from 'react';
import { prettyJson } from '../../../lib/format';
import { toolPreviewPath } from '../../../lib/imagePaths';
import type { ToolCard as ToolCardState } from '../../../session/state';
import { CopyButton } from '../../ui/CopyButton';
import { Spinner } from '../../ui/primitives';
import { ToolImagePreview } from '../ImagePreviews';
import { ProcessChip } from '../processes/ProcessChip';
import { OutputSection, Section } from './parts';
import { toolLineLabel, type ToolLineIconKey } from './toolLineLabel';

const ICON_MAP: Record<ToolLineIconKey, typeof Eye> = {
  read: Eye,
  search: Search,
  list: Folder,
  shell: SquareTerminal,
  edit: Pencil,
  web: Globe,
  mcp: Plug,
  subagent: Bot,
  todo: ListChecks,
  other: Wrench,
};

function hasToolDetail(card: ToolCardState, command: string | null): boolean {
  if (command !== null || card.output !== null || !card.completed || card.interrupted) {
    return true;
  }
  if (card.args === null || card.args === undefined) return false;
  if (typeof card.args === 'object') {
    return Object.keys(card.args as Record<string, unknown>).length > 0;
  }
  return String(card.args).trim().length > 0;
}

/** Icon glyph (14px): spinner while running, mapped tool icon when finished. */
export function QuietGlyph({ card, icon }: { card: ToolCardState; icon: ToolLineIconKey }) {
  if (!card.completed) return <Spinner className="h-3.5 w-3.5 text-muted" />;
  const Icon = ICON_MAP[icon];
  return (
    <Icon
      className={clsx('h-3.5 w-3.5 shrink-0', card.isError ? 'text-danger' : 'text-faint')}
      aria-label={card.isError ? 'failed' : undefined}
      aria-hidden={!card.isError || undefined}
    />
  );
}

/**
 * Compact tool line: `[icon 14] Verb  target  ›`.
 * Verb is faint, target is normal (mono for paths/commands), chevron only when
 * detail exists; clicking expands a 12px mono code block with args/output.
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
  const label = toolLineLabel(card);
  const detail = hasToolDetail(card, command);
  const previewPath = card.completed && !card.isError ? toolPreviewPath(card.name, card.output) : null;

  const rowContent = (
    <>
      <span className="flex w-3.5 shrink-0 justify-center">
        <QuietGlyph card={card} icon={label.icon} />
      </span>
      <span className={clsx('shrink-0', card.isError ? 'text-danger' : 'text-faint')}>
        {label.verb}
      </span>
      {label.target && (
        <span
          className={clsx(
            'min-w-0 truncate',
            label.mono && 'font-mono text-xs',
            card.isError ? 'text-danger' : 'text-fg',
          )}
        >
          {label.target}
        </span>
      )}
      {card.completed && card.isError && (
        <span className="shrink-0 rounded bg-danger/15 px-1.5 py-0.5 text-[10px] font-medium leading-none text-danger">
          Failed
        </span>
      )}
      {detail && (
        <ChevronRight
          className={clsx(
            'ml-auto h-3.5 w-3.5 shrink-0 text-faint opacity-0 transition group-hover:opacity-100 group-focus-visible:opacity-100',
            open && 'rotate-90 opacity-100',
          )}
          aria-hidden
        />
      )}
    </>
  );

  return (
    <div className="quiet-tool" data-tool={card.name}>
      <div className="group/quiet flex max-w-full items-center gap-1.5">
        {detail ? (
          <button
            type="button"
            onClick={() => setOpen((v) => !v)}
            aria-expanded={open}
            title={card.name}
            className={clsx(
              'group flex min-h-[24px] min-w-0 flex-1 items-center gap-2 rounded px-1 py-0.5 text-left text-[13px] leading-5 touch:min-h-[32px]',
              card.isError ? 'bg-danger/5 hover:bg-danger/10' : 'hover:bg-raised/60',
            )}
          >
            {rowContent}
          </button>
        ) : (
          <div
            title={card.name}
            className={clsx(
              'flex min-h-[24px] min-w-0 flex-1 items-center gap-2 rounded px-1 py-0.5 text-left text-[13px] leading-5 touch:min-h-[32px]',
              card.isError && 'bg-danger/5',
            )}
          >
            {rowContent}
          </div>
        )}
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
      {detail && open && (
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
