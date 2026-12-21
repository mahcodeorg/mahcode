// Pure telemetry derivation for the session telemetry panel.
// Math mirrors crates/mahcode-tui/src/telemetry.rs (telemetry_lines_with_compaction,
// render_compaction_settings) and the header watchdog label in render.rs.

import type { ServerMessage, SystemEvent, TokenUsage } from '../api/types';

/** Used only for the percentage when the catalog omits a limit (TUI FALLBACK_CONTEXT_WINDOW). */
export const FALLBACK_CONTEXT_WINDOW = 1_000_000;
/** Default automatic-compaction threshold as a share of the model window. */
export const DEFAULT_THRESHOLD_RATIO = 0.8;

export interface CompactionSettings {
  model: string | null;
  contextLimit: number | null;
  sessionModelContextWindow: number | null;
  customPrompt: boolean;
  settingsValid: boolean;
}

export interface WatchdogStatus {
  enabled: boolean;
  /** Whether `.mc/watchdog.md` enables the project watchdog for this session. */
  available?: boolean;
  frequencySeconds: number | null;
  running: boolean;
}

export interface LiveTelemetry {
  compaction: CompactionSettings | null;
  watchdog: WatchdogStatus | null;
}

export const EMPTY_LIVE_TELEMETRY: LiveTelemetry = { compaction: null, watchdog: null };

/** Folds the two telemetry-only events for `sessionId` into `state`. */
export function applyTelemetryMessage(state: LiveTelemetry, message: ServerMessage, sessionId: string): LiveTelemetry {
  if (message.kind !== 'event') return state;
  const event = message as SystemEvent;
  if (event.type === 'watchdog_status' && event.session_id === sessionId) {
    return { ...state, watchdog: { enabled: event.enabled, available: event.available ?? false, frequencySeconds: event.frequency_seconds, running: event.running } };
  }
  if (event.type === 'project_compaction_settings' && event.session_id === sessionId) {
    return {
      ...state,
      compaction: {
        model: event.model,
        contextLimit: event.context_limit,
        sessionModelContextWindow: event.session_model_context_window,
        customPrompt: event.custom_prompt,
        settingsValid: event.settings_valid,
      },
    };
  }
  return state;
}

export type ThresholdSource = 'configured' | 'capped' | 'default' | 'unknown' | 'invalid';

export interface CompactionThreshold {
  /** Effective token count that triggers automatic compaction, if known. */
  effective: number | null;
  configured: number | null;
  modelCap: number | null;
  source: ThresholdSource;
}

/** Effective threshold exactly as the TUI's `render_compaction_settings` reports it. */
export function compactionThreshold(settings: CompactionSettings | null, modelWindow: number | null): CompactionThreshold {
  const cap = positive(settings ? settings.sessionModelContextWindow : modelWindow);
  if (settings && !settings.settingsValid) return { effective: null, configured: null, modelCap: cap, source: 'invalid' };
  const configured = settings?.contextLimit ?? null;
  if (configured !== null && cap !== null) {
    return { effective: Math.min(configured, cap), configured, modelCap: cap, source: configured > cap ? 'capped' : 'configured' };
  }
  if (configured !== null) return { effective: configured, configured, modelCap: null, source: 'configured' };
  if (cap !== null) return { effective: Math.floor((cap * 80) / 100), configured: null, modelCap: cap, source: 'default' };
  return { effective: null, configured: null, modelCap: null, source: 'unknown' };
}

function positive(value: number | null | undefined): number | null {
  return value !== null && value !== undefined && value > 0 ? value : null;
}

/** Percentage in tenths, floored like the TUI's integer math (`prompt * 1000 / limit`). */
export function percentTenths(used: number, limit: number): number {
  if (limit <= 0) return 0;
  return Math.floor((used * 1000) / limit);
}

export function formatPercentTenths(tenths: number): string {
  return `${Math.floor(tenths / 10)}.${tenths % 10}%`;
}

export interface ContextView {
  /** Latest prompt size (last step's input tokens), or null before the first step. */
  used: number | null;
  window: number;
  windowKnown: boolean;
  /** 0..1+ share of the window. */
  ratio: number;
  /** True when a sane percentage exists: tokens reported, window known, usage <= window. */
  percentKnown: boolean;
  /** TUI-formatted percentage, e.g. `12.3%`; null when `percentKnown` is false. */
  percentLabel: string | null;
  threshold: CompactionThreshold;
  /** Share of the window where compaction triggers, for the meter marker. */
  thresholdRatio: number | null;
  level: 'ok' | 'warn' | 'over';
  /** True when tokens exceed a known window (show `>100%` rather than unknown). */
  overflow: boolean;
}

export function contextView(
  lastInputTokens: number | null,
  modelWindow: number | null | undefined,
  settings: CompactionSettings | null,
): ContextView {
  const known = positive(modelWindow ?? null) ?? positive(settings?.sessionModelContextWindow ?? null);
  const window = known ?? FALLBACK_CONTEXT_WINDOW;
  const threshold = compactionThreshold(settings, known);
  // 0 means "not reported" (e.g. Codex without a rollout file), never an empty context.
  const used = positive(lastInputTokens);
  // Never show nonsense (e.g. 992% from cumulative multi-call usage): a
  // percentage needs both numbers and must not exceed the window.
  const percentKnown = used !== null && known !== null && used <= known;
  const ratio = percentKnown ? used / window : 0;
  const thresholdRatio = threshold.effective !== null ? Math.min(1, threshold.effective / window) : null;
  let level: ContextView['level'] = 'ok';
  if (percentKnown && threshold.effective !== null) {
    if (used >= threshold.effective) level = 'over';
    else if (used >= threshold.effective * 0.85) level = 'warn';
  }
  const overflow = used !== null && known !== null && used > known;
  if (overflow) level = 'over';
  return {
    used,
    window,
    overflow,
    windowKnown: known !== null,
    ratio,
    percentKnown,
    percentLabel: percentKnown ? formatPercentTenths(percentTenths(used, window)) : null,
    threshold,
    thresholdRatio,
    level,
  };
}

/** Cumulative provider-reported session tokens (`TokenUsage::total`: input + output). */
export function usageTotal(usage: TokenUsage): number {
  return usage.input_tokens + usage.output_tokens;
}

/** Header label: `running`, `every 60s`, `on stop`, `off for this session`, or `not configured` (TUI render.rs watchdog label). */
export function watchdogLabel(status: WatchdogStatus | null): string {
  if (!status?.enabled) {
    if (!status) return 'off';
    return status.available ? 'off for this session' : 'not configured';
  }
  if (status.running) return 'running';
  if (status.frequencySeconds !== null) return `every ${status.frequencySeconds}s`;
  return 'on stop';
}

/** `128,000` style grouping used by the TUI telemetry readout. */
export function groupDigits(value: number): string {
  return Math.round(value).toLocaleString('en-US');
}
