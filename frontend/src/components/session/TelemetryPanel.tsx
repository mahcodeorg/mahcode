import { useNow } from '../../lib/useNow';
import { clsx } from 'clsx';
import { Pin, PinOff, X } from 'lucide-react';
import { useEffect, useState, type ReactNode } from 'react';
import type { AntigravityQuotaSnapshot, TokenUsage } from '../../api/types';
import { formatDuration, formatTokens, relativeTime } from '../../lib/format';
import type { QuotaProvider } from '../../session/quotaModel';
import { groupDigits, usageTotal, watchdogLabel, type ContextView, type LiveTelemetry } from '../../session/telemetry';
import { IconButton, Spinner } from '../ui/primitives';
import { QuotaSection } from './overview/QuotaSection';

export interface TelemetryQuota {
  provider?: QuotaProvider;
  snapshot: AntigravityQuotaSnapshot | null;
  stale: boolean;
  loading?: boolean;
  onRefresh?: () => void;
}

export interface TelemetryPanelData {
  view: ContextView;
  usage: TokenUsage;
  live: LiveTelemetry;
  model: string | null;
  agent: string | null;
  projectPath: string | null;
  running: boolean;
  compacting: boolean;
  turnStartedAt: number | null;
  createdAt: string | null;
  subagents: { total: number; running: number };
  connected: boolean;
  quota?: TelemetryQuota | null;
}

function Section({ title, children, aside }: { title: string; children: ReactNode; aside?: ReactNode }) {
  return (
    <section className="px-4 py-3">
      <div className="mb-2 flex items-center justify-between">
        <h3 className="text-[11px] font-semibold uppercase tracking-wide text-faint">{title}</h3>
        {aside}
      </div>
      {children}
    </section>
  );
}

function Row({ label, children, mono }: { label: string; children: ReactNode; mono?: boolean }) {
  return (
    <div className="flex items-baseline justify-between gap-4 py-0.5 text-[13px]">
      <span className="shrink-0 text-muted">{label}</span>
      <span className={clsx('min-w-0 truncate text-right tabular-nums text-fg', mono && 'font-mono text-[12px]')}>{children}</span>
    </div>
  );
}

function Switch({ checked, disabled, onChange, label }: { checked: boolean; disabled?: boolean; onChange: (v: boolean) => void; label: string }) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={label}
      disabled={disabled}
      onClick={() => onChange(!checked)}
      className={clsx(
        'relative inline-flex h-5 w-9 shrink-0 items-center rounded-full transition-colors disabled:opacity-40',
        checked ? 'bg-accent' : 'bg-border',
      )}
    >
      <span className={clsx('inline-block h-4 w-4 rounded-full shadow transition-transform', checked ? 'translate-x-[18px] bg-accent-fg' : 'translate-x-0.5 bg-white')} />
    </button>
  );
}

function Ticking({ since }: { since: number }) {
  const [now, setNow] = useState(Date.now());
  useEffect(() => {
    const timer = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, []);
  return <>{formatDuration(now - since)}</>;
}

const BAR_TONE = { ok: 'bg-accent', warn: 'bg-warn', over: 'bg-danger' } as const;

function ContextMeter({ view }: { view: ContextView }) {
  const { threshold } = view;
  return (
    <>
      <div className="mb-2 flex items-baseline justify-between tabular-nums">
        <span className="text-[15px] font-medium text-fg">
          {view.used !== null ? groupDigits(view.used) : '—'}
          <span className="text-muted"> / {view.windowKnown ? groupDigits(view.window) : 'unknown'}</span>
        </span>
        <span className="text-[13px] text-muted">{view.percentLabel ?? (view.used !== null ? 'unknown' : 'no prompt yet')}</span>
      </div>
      <div className="relative h-1.5 rounded-full bg-raised" aria-hidden>
        <div className={clsx('h-full rounded-full transition-[width] duration-500', BAR_TONE[view.level])} style={{ width: `${Math.min(100, view.ratio * 100)}%` }} />
        {view.thresholdRatio !== null && (
          <div className="absolute -top-1 h-3.5 w-px bg-fg/50" style={{ left: `${view.thresholdRatio * 100}%` }} title="Auto-compaction threshold" />
        )}
      </div>
      <p className="mt-1.5 text-[12px] text-faint">
        {threshold.effective !== null
          ? `Auto-compacts at ${formatTokens(threshold.effective)}${threshold.source === 'default' ? ' (80% of window)' : ''}`
          : threshold.source === 'invalid'
            ? 'Compaction settings unavailable (.mc/compact.md)'
            : 'Compaction threshold unknown (model window unknown)'}
      </p>
    </>
  );
}

export function TelemetryPanel({
  data,
  pinned,
  canPin,
  onTogglePin,
  onClose,
  onCompact,
  onWatchdog,
}: {
  data: TelemetryPanelData;
  pinned: boolean;
  canPin: boolean;
  onTogglePin: () => void;
  onClose: () => void;
  onCompact: () => void;
  onWatchdog: (enabled: boolean) => void;
}) {
  const now = useNow();
  const { view, usage, live } = data;
  const settings = live.compaction;
  const wd = live.watchdog;
  const t = view.threshold;
  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="flex shrink-0 items-center justify-between py-1 pl-4 pr-1">
        <h2 className="text-sm font-semibold">Telemetry</h2>
        <div className="flex">
          {canPin && (
            <IconButton label={pinned ? 'Unpin panel' : 'Pin as side panel'} onClick={onTogglePin} className="h-9 w-9">
              {pinned ? <PinOff className="h-4 w-4" /> : <Pin className="h-4 w-4" />}
            </IconButton>
          )}
          <IconButton label="Close telemetry" onClick={onClose} className="h-9 w-9">
            <X className="h-4 w-4" />
          </IconButton>
        </div>
      </div>
      <div className="scroll-thin min-h-0 flex-1 divide-y divide-border/60 overflow-y-auto pb-2">
        <Section title="Context">
          <ContextMeter view={view} />
        </Section>
        {data.quota?.snapshot?.available && data.quota.snapshot.groups.length > 0 && (
          <Section title="Quotas">
            <QuotaSection
              provider={data.quota.provider ?? 'antigravity'}
              snapshot={data.quota.snapshot}
              stale={data.quota.stale}
              loading={data.quota.loading}
              onRefresh={data.quota.onRefresh}
            />
          </Section>
        )}
        <Section title="Tokens" aside={<span className="text-[11px] text-faint">session total</span>}>
          <Row label="Input">{groupDigits(usage.input_tokens)}</Row>
          <Row label="Output">{groupDigits(usage.output_tokens)}</Row>
          {usage.reasoning_tokens > 0 && <Row label="Reasoning">{groupDigits(usage.reasoning_tokens)}</Row>}
          <Row label="Cache read">{groupDigits(usage.cache_read_tokens)}</Row>
          <Row label="Cache write">{groupDigits(usage.cache_write_tokens)}</Row>
          <Row label="Total">{groupDigits(usageTotal(usage))}</Row>
        </Section>
        <Section
          title="Compaction"
          aside={
            <button
              type="button"
              onClick={onCompact}
              disabled={data.running || data.compacting || !data.connected}
              className="flex min-h-[28px] items-center gap-1.5 rounded-md px-2 text-[12px] font-medium text-accent hover:bg-accent/10 disabled:text-faint disabled:hover:bg-transparent"
            >
              {data.compacting && <Spinner className="h-3 w-3" />}
              {data.compacting ? 'Compacting' : 'Compact now'}
            </button>
          }
        >
          {settings && !settings.settingsValid ? (
            <Row label="Status">
              <span className="text-warn">Unavailable (.mc/compact.md)</span>
            </Row>
          ) : (
            <>
              <Row label="Threshold">{t.effective !== null ? groupDigits(t.effective) : 'unknown'}</Row>
              {t.configured !== null && <Row label="Configured">{groupDigits(t.configured)}</Row>}
              <Row label="Model cap">{t.modelCap !== null ? groupDigits(t.modelCap) : 'unavailable'}</Row>
              <Row label="Model" mono={!!settings?.model}>
                {settings?.model ?? <span className="text-muted">session model</span>}
              </Row>
              <Row label="Instructions">{settings?.customPrompt ? 'custom' : 'built-in'}</Row>
            </>
          )}
        </Section>
        <Section
          title="Watchdog"
          aside={<Switch checked={!!wd?.enabled} disabled={!data.connected || !wd || wd.available === false} onChange={onWatchdog} label="Session watchdog" />}
        >
          <Row label="Status">
            {wd?.running ? (
              <span className="flex items-center gap-1.5 text-accent">
                <span className="pulse-dot h-1.5 w-1.5 rounded-full bg-working" /> evaluating
              </span>
            ) : wd?.enabled ? (
              'idle'
            ) : wd?.available === false ? (
              <span className="text-warn">unavailable (.mc/watchdog.md)</span>
            ) : (
              <span className="text-muted">off for this session</span>
            )}
          </Row>
          {wd?.enabled && <Row label="Frequency">{wd.frequencySeconds !== null ? `every ${wd.frequencySeconds}s` : watchdogLabel(wd)}</Row>}
        </Section>
        <Section title="Session">
          <Row label="Status">
            {data.running ? (
              <span className="text-accent">
                running {data.turnStartedAt !== null && <Ticking since={data.turnStartedAt} />}
              </span>
            ) : (
              'idle'
            )}
          </Row>
          <Row label="Model" mono>
            {data.model ?? 'default'}
          </Row>
          {data.agent && <Row label="Agent">{data.agent}</Row>}
          <Row label="Subagents">
            {data.subagents.total === 0 ? 'none' : `${data.subagents.running} running · ${data.subagents.total} total`}
          </Row>
          {data.createdAt && <Row label="Started">{relativeTime(data.createdAt, now)}</Row>}
          {data.projectPath && (
            <div className="mt-1 truncate font-mono text-[11px] text-faint" title={data.projectPath}>
              {data.projectPath}
            </div>
          )}
        </Section>
      </div>
    </div>
  );
}
