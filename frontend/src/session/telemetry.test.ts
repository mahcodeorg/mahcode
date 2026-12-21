import { describe, expect, it } from 'vitest';
import type { ServerMessage } from '../api/types';
import {
  applyTelemetryMessage,
  compactionThreshold,
  contextView,
  EMPTY_LIVE_TELEMETRY,
  FALLBACK_CONTEXT_WINDOW,
  formatPercentTenths,
  groupDigits,
  percentTenths,
  usageTotal,
  watchdogLabel,
  type CompactionSettings,
} from './telemetry';

const SID = 's-1';
const settings = (over: Partial<CompactionSettings> = {}): CompactionSettings => ({
  model: null,
  contextLimit: null,
  sessionModelContextWindow: 200_000,
  customPrompt: false,
  settingsValid: true,
  ...over,
});

describe('compactionThreshold', () => {
  it('uses min(configured, model cap)', () => {
    expect(compactionThreshold(settings({ contextLimit: 150_000 }), null)).toEqual({
      effective: 150_000,
      configured: 150_000,
      modelCap: 200_000,
      source: 'configured',
    });
    expect(compactionThreshold(settings({ contextLimit: 300_000 }), null)).toMatchObject({ effective: 200_000, source: 'capped' });
  });

  it('uses configured limit when the cap is unknown', () => {
    expect(compactionThreshold(settings({ contextLimit: 90_000, sessionModelContextWindow: null }), null)).toMatchObject({
      effective: 90_000,
      modelCap: null,
    });
  });

  it('defaults to 80% of the model window', () => {
    expect(compactionThreshold(settings(), null)).toMatchObject({ effective: 160_000, source: 'default' });
    expect(compactionThreshold(null, 128_000)).toMatchObject({ effective: 102_400, source: 'default' });
  });

  it('reports unknown and invalid states', () => {
    expect(compactionThreshold(null, null).source).toBe('unknown');
    expect(compactionThreshold(settings({ sessionModelContextWindow: 0 }), null).source).toBe('unknown');
    expect(compactionThreshold(settings({ settingsValid: false }), null)).toMatchObject({ effective: null, source: 'invalid' });
  });
});

describe('contextView', () => {
  it('floors percentages to tenths like the TUI', () => {
    expect(percentTenths(64_000, 128_000)).toBe(500);
    expect(formatPercentTenths(percentTenths(1, 3))).toBe('33.3%');
    expect(contextView(12_345, 100_000, null).percentLabel).toBe('12.3%');
  });

  it('falls back to a 1M window for the percentage only', () => {
    const view = contextView(10_000, undefined, null);
    expect(view.window).toBe(FALLBACK_CONTEXT_WINDOW);
    expect(view.windowKnown).toBe(false);
    expect(view.threshold.source).toBe('unknown');
    expect(view.thresholdRatio).toBeNull();
  });

  it('prefers the catalog window, then the settings window', () => {
    expect(contextView(0, 400_000, settings()).window).toBe(400_000);
    expect(contextView(0, null, settings()).window).toBe(200_000);
  });

  it('grades the level against the effective threshold', () => {
    expect(contextView(100_000, 200_000, null).level).toBe('ok');
    expect(contextView(140_000, 200_000, null).level).toBe('warn');
    expect(contextView(160_000, 200_000, null).level).toBe('over');
    expect(contextView(null, 200_000, null)).toMatchObject({ level: 'ok', percentLabel: null, thresholdRatio: 0.8 });
  });
});

describe('live telemetry events', () => {
  const event = (body: object) => ({ kind: 'event', ...body }) as ServerMessage;

  it('folds watchdog and compaction settings for the session only', () => {
    let state = applyTelemetryMessage(
      EMPTY_LIVE_TELEMETRY,
      event({ type: 'watchdog_status', session_id: SID, enabled: true, frequency_seconds: 60, running: false }),
      SID,
    );
    state = applyTelemetryMessage(
      state,
      event({
        type: 'project_compaction_settings',
        session_id: SID,
        model: 'm',
        context_limit: 1000,
        session_model_context_window: 2000,
        custom_prompt: true,
        settings_valid: true,
      }),
      SID,
    );
    const other = applyTelemetryMessage(state, event({ type: 'watchdog_status', session_id: 'x', enabled: false, frequency_seconds: null, running: false }), SID);
    expect(other).toBe(state);
    expect(state.watchdog).toEqual({ enabled: true, available: false, frequencySeconds: 60, running: false });
    expect(state.compaction).toEqual({ model: 'm', contextLimit: 1000, sessionModelContextWindow: 2000, customPrompt: true, settingsValid: true });
  });
});

describe('labels', () => {
  it('formats watchdog like the TUI header', () => {
    expect(watchdogLabel(null)).toBe('off');
    expect(watchdogLabel({ enabled: true, available: true, frequencySeconds: 30, running: true })).toBe('running');
    expect(watchdogLabel({ enabled: true, available: true, frequencySeconds: 30, running: false })).toBe('every 30s');
    expect(watchdogLabel({ enabled: true, available: true, frequencySeconds: null, running: false })).toBe('on stop');
    expect(watchdogLabel({ enabled: false, available: true, frequencySeconds: null, running: false })).toBe('off for this session');
    expect(watchdogLabel({ enabled: false, available: false, frequencySeconds: null, running: false })).toBe('not configured');
  });

  it('totals input + output and groups digits', () => {
    expect(usageTotal({ input_tokens: 10, output_tokens: 5, reasoning_tokens: 99, cache_read_tokens: 7, cache_write_tokens: 1 })).toBe(15);
    expect(groupDigits(128000)).toBe('128,000');
  });
});

describe('context percentage hardening', () => {
  it('treats usage above the window, or a missing window, as overflow or unknown', () => {
    const over = contextView(1_984_000, 200_000, null);
    expect(over).toMatchObject({ percentKnown: false, percentLabel: null, ratio: 0, level: 'over', overflow: true, used: 1_984_000 });
    expect(contextView(10_000, null, null)).toMatchObject({ percentKnown: false, percentLabel: null });
    expect(contextView(null, 200_000, null).percentKnown).toBe(false);
    expect(contextView(200_000, 200_000, null)).toMatchObject({ percentKnown: true, percentLabel: '100.0%' });
  });
});
