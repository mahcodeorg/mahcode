import { useNow } from '../../../lib/useNow';
import { clsx } from 'clsx';
import { AlertCircle, Play } from 'lucide-react';
import { useState } from 'react';
import type { ReflectionRunRecord, ReflectionRunStatus, ReflectionSettings } from '../../../api/memoryTypes';
import type { ModelInfo } from '../../../api/types';
import { relativeTime } from '../../../lib/format';
import { ModelPicker } from '../../session/ModelPicker';
import { Button, Spinner } from '../../ui/primitives';
import { Switch } from '../../ui/Switch';
import { Notice } from '../SettingsParts';
import { MemoryMcpHelp } from './MemoryMcpHelp';
import { runNowDisabledReason, RUNS_PREVIEW_COUNT } from './memoryState';

const RUN_STATUS_STYLE: Record<ReflectionRunStatus, string> = {
  running: 'bg-accent/15 text-accent',
  succeeded: 'bg-success/15 text-success',
  failed: 'bg-danger/15 text-danger',
  cancelled: 'bg-raised text-muted',
};

const compactInputClass =
  'w-full min-h-[38px] rounded-lg border border-border bg-surface px-2.5 text-sm text-fg focus:border-accent focus:outline-none';

export interface ReflectionSectionProps {
  draft: ReflectionSettings;
  saved: ReflectionSettings;
  models: ModelInfo[];
  runs: ReflectionRunRecord[];
  loading: boolean;
  loaded?: boolean;
  saving: boolean;
  running: boolean;
  dirty: boolean;
  error: string | null;
  runsError?: string | null;
  onChange: (patch: Partial<ReflectionSettings>) => void;
  onSave: () => void;
  onRunNow: () => void;
  onRetry?: () => void;
}

export function ReflectionSection({
  draft,
  saved,
  models,
  runs,
  loading,
  loaded = true,
  saving,
  running,
  dirty,
  error,
  runsError = null,
  onChange,
  onSave,
  onRunNow,
  onRetry,
}: ReflectionSectionProps) {
  const now = useNow();
  const [showAllRuns, setShowAllRuns] = useState(false);
  const runDisabledReason = runNowDisabledReason(draft, saved, running);
  const fieldsDisabled = loading || !loaded;
  const loadFailed = !loaded && !loading && Boolean(error);

  return (
    <section className="space-y-3" aria-label="Reflection settings">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h3 className="text-xs font-medium text-fg">Self-reflection</h3>
        <div className="flex items-center gap-2">
          <Button
            variant="secondary"
            className="min-h-[34px] px-3 text-xs"
            disabled={Boolean(runDisabledReason) || fieldsDisabled}
            title={runDisabledReason ?? 'Run memory reflection now'}
            onClick={onRunNow}
          >
            {running ? <Spinner className="h-3.5 w-3.5" /> : <Play className="h-3.5 w-3.5" aria-hidden />}
            <span>{running ? 'Running…' : 'Run now'}</span>
          </Button>
          <Button
            variant="primary"
            className="min-h-[34px] px-3 text-xs"
            disabled={!dirty || saving || fieldsDisabled}
            onClick={onSave}
          >
            {saving ? <Spinner className="h-3.5 w-3.5" /> : null}
            <span>{dirty ? 'Save changes' : 'Saved'}</span>
          </Button>
        </div>
      </div>

      {error && (
        <Notice tone="danger">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="flex min-w-0 items-start gap-2">
              <AlertCircle className="mt-0.5 h-3.5 w-3.5 shrink-0" aria-hidden />
              <span className="min-w-0 break-words">{error}</span>
            </div>
            {loadFailed && onRetry && (
              <Button variant="secondary" className="min-h-[30px] shrink-0 px-2.5 text-xs" onClick={onRetry}>
                Try again
              </Button>
            )}
          </div>
        </Notice>
      )}

      {!loadFailed && (
        <>
          <div className="divide-y divide-border rounded-xl border border-border bg-bg/40">
            <div className="flex items-center justify-between gap-3 p-3.5">
              <div className="min-w-0">
                <div className="text-sm font-medium text-fg">Nightly self-reflection</div>
                <div className="text-xs text-muted">
                  Periodically review idle sessions and extract durable preferences and facts.
                </div>
              </div>
              <Switch
                label="Nightly self-reflection"
                checked={draft.enabled}
                disabled={fieldsDisabled}
                onChange={(enabled) => onChange({ enabled })}
              />
            </div>

            <div className="flex flex-col gap-2 p-3.5 sm:flex-row sm:items-center sm:justify-between">
              <div className="min-w-0">
                <div className="text-sm font-medium text-fg">Reflection model</div>
                <div className="text-xs text-muted">
                  Direct provider model used for reflection (external CLI engines excluded).
                </div>
              </div>
              <div className="flex items-center gap-1.5 sm:shrink-0">
                <ModelPicker
                  models={models}
                  value={draft.model}
                  onChange={(model) => onChange({ model })}
                  nativeOnly
                  placement="down"
                  disabled={fieldsDisabled}
                />
                {draft.model && (
                  <Button
                    variant="ghost"
                    className="min-h-[34px] px-2 text-xs"
                    disabled={fieldsDisabled}
                    onClick={() => onChange({ model: null })}
                  >
                    Clear
                  </Button>
                )}
              </div>
            </div>

            <div className="grid grid-cols-1 gap-3 p-3.5 sm:grid-cols-3">
              <label className="block min-w-0">
                <span className="mb-1 block text-xs font-medium text-fg">Run at (local time)</span>
                <input
                  type="time"
                  aria-label="Run at (local time)"
                  className={compactInputClass}
                  value={draft.run_at}
                  disabled={fieldsDisabled}
                  onChange={(e) => onChange({ run_at: e.target.value })}
                />
              </label>

              <label className="block min-w-0">
                <span className="mb-1 block text-xs font-medium text-fg">Min idle (minutes)</span>
                <input
                  type="number"
                  aria-label="Min idle minutes"
                  min={5}
                  max={10080}
                  className={compactInputClass}
                  value={draft.min_idle_minutes}
                  disabled={fieldsDisabled}
                  onChange={(e) => {
                    const n = Number.parseInt(e.target.value, 10);
                    if (!Number.isNaN(n)) onChange({ min_idle_minutes: n });
                  }}
                />
              </label>

              <label className="block min-w-0">
                <span className="mb-1 block text-xs font-medium text-fg">Max sessions / run</span>
                <input
                  type="number"
                  aria-label="Max sessions per run"
                  min={1}
                  max={500}
                  className={compactInputClass}
                  value={draft.max_sessions_per_run}
                  disabled={fieldsDisabled}
                  onChange={(e) => {
                    const n = Number.parseInt(e.target.value, 10);
                    if (!Number.isNaN(n)) onChange({ max_sessions_per_run: n });
                  }}
                />
              </label>
            </div>

            <div className="flex items-center justify-between gap-3 p-3.5">
              <div className="min-w-0">
                <div className="text-sm font-medium text-fg">Let agents use memory</div>
                <div className="text-xs text-muted">
                  Adds a memory tool for native models and exposes memory MCP tools. External CLI engines (Claude
                  Code, Antigravity) can read and save memories through the mahcode MCP server.
                </div>
              </div>
              <Switch
                label="Let agents use memory"
                checked={draft.expose_to_agents}
                disabled={fieldsDisabled}
                onChange={(expose_to_agents) => onChange({ expose_to_agents })}
              />
            </div>
          </div>

          <MemoryMcpHelp enabled={draft.expose_to_agents} />

          {(runs.length > 0 || runsError) && (
            <div className="space-y-1.5">
              <div className="text-xs font-medium text-muted">
                {runs.length > 0 ? `Recent runs (${runs.length})` : 'Recent runs'}
              </div>
              {runsError && (
                <Notice tone="danger">
                  <div className="flex items-start gap-2">
                    <AlertCircle className="mt-0.5 h-3.5 w-3.5 shrink-0" aria-hidden />
                    <span className="min-w-0 break-words">{runsError}</span>
                  </div>
                </Notice>
              )}
              {runs.length > 0 && (
                <>
                  <div className="scroll-thin max-h-80 divide-y divide-border overflow-y-auto rounded-xl border border-border bg-bg/40">
                    {(showAllRuns ? runs : runs.slice(0, RUNS_PREVIEW_COUNT)).map((run) => (
                      <div
                        key={run.id}
                        className="flex flex-wrap items-center justify-between gap-x-3 gap-y-1 px-3.5 py-2 text-xs"
                      >
                        <div className="flex min-w-0 items-center gap-2">
                          <span
                            className={clsx(
                              'inline-flex shrink-0 items-center rounded-md px-1.5 py-0.5 text-[11px] font-medium capitalize',
                              RUN_STATUS_STYLE[run.status],
                            )}
                            title={run.error ?? undefined}
                          >
                            {run.status}
                          </span>
                          <span className="text-muted capitalize">{run.trigger}</span>
                          <span className="text-faint" title={run.started_at}>
                            {relativeTime(run.started_at, now)}
                          </span>
                          {run.error && (
                            <span className="inline-flex items-center gap-1 truncate text-danger" title={run.error}>
                              <AlertCircle className="h-3 w-3 shrink-0" aria-hidden />
                              <span className="truncate">{run.error}</span>
                            </span>
                          )}
                        </div>
                        <div className="flex shrink-0 items-center gap-2 font-mono text-[11px] text-muted">
                          <span>
                            +{run.added} ~{run.updated} ⤳{run.superseded}
                          </span>
                          <span className="text-faint">· {run.sessions_seen}s</span>
                        </div>
                      </div>
                    ))}
                  </div>
                  {runs.length > RUNS_PREVIEW_COUNT && (
                    <button
                      type="button"
                      onClick={() => setShowAllRuns((v) => !v)}
                      className="text-xs text-muted transition-colors hover:text-fg"
                    >
                      {showAllRuns ? 'Show fewer runs' : `Show all ${runs.length} runs`}
                    </button>
                  )}
                </>
              )}
            </div>
          )}
        </>
      )}
    </section>
  );
}
