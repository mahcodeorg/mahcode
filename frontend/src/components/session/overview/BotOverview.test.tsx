import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import type { Automation } from '../../../api/automationTypes';
import type { BotView } from '../../../api/bots';
import type { ApiClient } from '../../../api/http';
import type { ModelInfo, SessionRecord } from '../../../api/types';
import type { SessionMcp } from '../../../session/useSessionMcp';
import { BOT_CARD_WIDTH, CARD_WIDTH, transcriptInset } from '../../../session/overviewModel';
import { BotAvatarPicker } from '../../bots/BotAvatarPicker';
import { BotOverview } from './BotOverview';
import { CompactorSettingsForm } from './CompactorSettingsModal';

const bot: BotView = {
  id: 'bot-1',
  project_id: 'p1',
  session_id: 'sess-bot-1',
  name: 'Release Manager',
  icon: 'shield',
  color: 'purple',
  instructions: 'Track release readiness across every workspace.',
  compactor_model: null,
  compactor_prompt: null,
  auto_compact_tokens: 200_000,
  keep_recent_turns: 5,
  created_at: 1,
  updated_at: 1,
  status: 'idle',
  unread: false,
  attention: null,
  context_tokens: 142_000,
  selected_model: 'anthropic/claude-sonnet-4',
  managed_session_count: 2,
  schedule_count: 1,
  latest_checkpoint: null,
};

const mcp: SessionMcp = {
  data: [{ name: 'local-mahcode', source: 'builtin', status: 'connected; discovered 10 tools' }],
  loading: false,
  error: null,
  reload: () => undefined,
  refresh: () => undefined,
};

const schedules: Automation[] = [
  {
    id: 'auto-1',
    name: 'Daily standup ping',
    project_id: 'p1',
    project_name: 'mahcode',
    prompt: 'Summarize open work',
    schedule: { type: 'interval', every_seconds: 3600 },
    schedule_description: 'Every hour',
    enabled: true,
    model: null,
    agent: null,
    session_ttl_seconds: null,
    overlap: 'skip',
    catch_up: 'skip',
    next_run_at: '2026-12-22T12:00:00Z',
    last_run: {
      id: 'run-1',
      automation_id: 'auto-1',
      session_id: 'sess-bot-1',
      trigger: 'schedule',
      scheduled_for: '2026-12-22T11:00:00Z',
      started_at: '2026-12-22T11:00:00Z',
      finished_at: '2026-12-22T11:00:05Z',
      status: 'succeeded',
      error: null,
    },
    target_bot_id: 'bot-1',
    created_at: '2026-12-22T10:00:00Z',
    updated_at: '2026-12-22T10:00:00Z',
  },
];

const managedSessions: SessionRecord[] = [
  {
    id: 'worker-1',
    project_id: 'p1',
    parent_session_id: null,
    owner_session_id: 'sess-bot-1',
    agent: 'coder',
    title: 'Fix flaky test',
    status: 'running',
    selected_model: 'anthropic/claude-sonnet-4',
    created_at: '2026-12-22T11:00:00Z',
    updated_at: '2026-12-22T11:05:00Z',
  },
  {
    id: 'worker-2',
    project_id: 'p1',
    parent_session_id: null,
    owner_session_id: 'sess-bot-1',
    agent: 'reviewer',
    title: 'Audit PR #42',
    status: 'idle',
    attention: 'question',
    selected_model: 'anthropic/claude-sonnet-4',
    created_at: '2026-12-22T11:00:00Z',
    updated_at: '2026-12-22T11:05:00Z',
  },
];

describe('BotOverview', () => {
  it('renders charter, context meter, compact button, schedules, managed sessions, and MCP', () => {
    const html = renderToStaticMarkup(
      <BotOverview
        api={{} as ApiClient}
        bot={bot}
        mcp={mcp}
        mode="floating"
        managedSessions={managedSessions}
        initialSchedules={schedules}
        actions={{
          onUpdateBot: async () => bot,
          onCompactBot: async () => ({
            checkpoint_id: null,
            summary: null,
            compactor_model: null,
            kept_tail_messages: 4,
            compacted_messages: 0,
            noop: true,
          }),
          onDeleteBot: async () => undefined,
          onStopSession: () => undefined,
          onOpenSession: () => undefined,
        }}
        onCollapse={() => undefined}
      />,
    );

    expect(html).toContain('Release Manager');
    expect(html).toContain('Change bot avatar');
    expect(html).toContain('h-14 w-14');
    expect(html).toContain('Track release readiness across every workspace.');
    expect(html).toContain('142k / 200k');
    expect(html).toContain('Compact now');
    expect(html).toContain('whitespace-nowrap');
    expect(html).toContain('Global utility model');
    expect(html).toContain('Auto 200k · Keep 5 turns');
    expect(html).toContain('Compactor settings');
    expect(html).not.toContain('id="bot-compactor-prompt"');
    expect(html).toContain('Delete bot');
    expect(html).toContain('Daily standup ping');
    expect(html).toContain('Every hour');
    expect(html).toContain('last succeeded');
    expect(html).toContain('Add schedule');
    expect(html).toContain('Fix flaky test');
    expect(html).toContain('Audit PR #42');
    expect(html).toContain('Stop Fix flaky test');
    expect(html).toContain('question');
    expect(html).toContain('local-mahcode');
  });

  it('uses a wider card width for BotOverview than standard OverviewCard', () => {
    expect(BOT_CARD_WIDTH).toBe(340);
    expect(BOT_CARD_WIDTH).toBeGreaterThan(CARD_WIDTH);
    expect(transcriptInset(1400, BOT_CARD_WIDTH)).toBe(372);
  });

  it('renders BotAvatarPicker with responsive auto-fill grid and square fluid tiles', () => {
    const html = renderToStaticMarkup(
      <BotAvatarPicker value="avatar:3" onChange={() => undefined} />,
    );
    expect(html).toContain('grid-cols-[repeat(auto-fill,minmax(48px,1fr))]');
    expect(html).toContain('aspect-square w-full');
    expect(html).toContain('h-full w-full');
    expect(html).toContain('#4 / 200');
  });

  it('renders CompactorSettingsForm with ModelPicker, AutoCompactSlider, keep turns, spacious prompt, and error alert', () => {
    const models: ModelInfo[] = [
      { id: 'wirellm/smart', name: 'WireLLM Smart', provider: 'wirellm', status: 'configured', isActive: true },
      { id: 'antigravity/gemini-3.8-flash-high', name: 'Gemini 3.8 Flash', provider: 'antigravity', status: 'discovered', isActive: false },
    ];
    const html = renderToStaticMarkup(
      <CompactorSettingsForm
        bot={{
          ...bot,
          compactor_model: 'wirellm/smart',
          compactor_prompt: 'Keep release blockers intact.',
          auto_compact_tokens: 300_000,
          keep_recent_turns: 8,
        }}
        models={models}
        error="Save failed"
        onSave={() => undefined}
        onClose={() => undefined}
      />,
    );

    expect(html).toContain('Compactor settings');
    expect(html).toContain('Release Manager');
    expect(html).toContain('WireLLM Smart');
    expect(html).toContain('aria-haspopup="listbox"');
    expect(html).toContain('Clear');
    expect(html).toContain('global utility model');
    expect(html).toContain('type="range"');
    expect(html).toContain('value="300000"');
    expect(html).toContain('300k tokens');
    expect(html).toContain('id="bot-keep-turns"');
    expect(html).toContain('value="8"');
    expect(html).toContain('id="bot-compactor-prompt"');
    expect(html).toContain('rows="8"');
    expect(html).toContain('min-h-[180px]');
    expect(html).toContain('Keep release blockers intact.');
    expect(html).toContain('Save failed');
    expect(html).toContain('Save settings');
    expect(html).toContain('Cancel');
  });
});
