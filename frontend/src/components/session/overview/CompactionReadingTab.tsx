import { clsx } from 'clsx';
import { ChevronDown, ChevronRight } from 'lucide-react';
import type { CompactionLiveInput } from '../../../api/types';

function roleBadgeClass(role: string): string {
  if (role === 'user') return 'bg-accent/15 text-accent';
  if (role === 'assistant') return 'bg-success/15 text-success';
  if (role === 'tool') return 'bg-warn/15 text-warn';
  return 'bg-fg/10 text-muted';
}

export function CompactionReadingTab({
  input,
  model,
  prevOpen,
  setPrevOpen,
}: {
  input: CompactionLiveInput | null;
  model?: string | null;
  prevOpen: boolean;
  setPrevOpen: (v: boolean) => void;
}) {
  if (!input) {
    return <p className="text-sm text-muted">Input details are not ready yet.</p>;
  }
  return (
    <div className="space-y-3">
      <div className="grid grid-cols-2 gap-2 sm:grid-cols-4">
        <StatCard label="Model" value={model ?? '—'} mono />
        <StatCard label="Older read" value={`${input.older_message_count} msgs`} />
        <StatCard label="Kept verbatim" value={`${input.kept_turns} turns (${input.kept_tail_count} msgs)`} />
        <StatCard label="Prompt size" value={`${input.input_chars.toLocaleString()} chars`} />
      </div>

      {input.has_previous_checkpoint ? (
        <section className="rounded-lg border border-border bg-bg/50">
          <button
            type="button"
            onClick={() => setPrevOpen(!prevOpen)}
            className="flex w-full items-center justify-between gap-2 px-3 py-2 text-left text-xs font-medium text-muted hover:text-fg"
          >
            <span className="flex items-center gap-1.5">
              {prevOpen ? (
                <ChevronDown className="h-3.5 w-3.5" aria-hidden />
              ) : (
                <ChevronRight className="h-3.5 w-3.5" aria-hidden />
              )}
              Previous checkpoint
            </span>
            <span className="tabular-nums text-[11px] text-faint">
              {input.previous_checkpoint_chars.toLocaleString()} chars
            </span>
          </button>
          {prevOpen ? (
            <pre className="scroll-thin max-h-56 overflow-y-auto whitespace-pre-wrap break-words border-t border-border/60 px-3 py-2 font-mono text-[11px] leading-relaxed text-fg/90">
              {input.previous_checkpoint_preview ?? ''}
            </pre>
          ) : null}
        </section>
      ) : null}

      <section className="space-y-1.5">
        <h3 className="text-xs font-medium text-muted">
          Older messages ({input.older_messages.length}
          {input.omitted_messages > 0 ? ` shown, ${input.omitted_messages} omitted` : ''})
        </h3>
        <ul className="scroll-thin max-h-[40dvh] space-y-1.5 overflow-y-auto pr-1">
          {input.older_messages.map((item, i) => (
            <li key={`${item.created_at}-${i}`} className="rounded-lg border border-border/60 bg-bg/40 px-2.5 py-2">
              <div className="mb-1 flex items-center justify-between gap-2 text-[10px]">
                <span className={clsx('rounded px-1.5 py-0.5 font-medium uppercase tracking-wide', roleBadgeClass(item.role))}>
                  {item.role}
                </span>
                <span className="tabular-nums text-faint">{item.chars.toLocaleString()} chars</span>
              </div>
              <p className="whitespace-pre-wrap break-words font-mono text-[11px] leading-snug text-fg/85">
                {item.preview || '(empty)'}
              </p>
            </li>
          ))}
        </ul>
      </section>
    </div>
  );
}

function StatCard({ label, value, mono = false }: { label: string; value: string; mono?: boolean }) {
  return (
    <div className="rounded-lg border border-border/60 bg-fg/[0.03] px-2.5 py-2">
      <p className="text-[10px] uppercase tracking-wider text-faint">{label}</p>
      <p className={clsx('mt-0.5 truncate text-xs font-medium text-fg tabular-nums', mono && 'font-mono')}>
        {value}
      </p>
    </div>
  );
}
