import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import type { Automation } from '../../../api/automationTypes';
import type { BotView } from '../../../api/bots';
import type { ApiClient } from '../../../api/http';
import type { SessionRecord } from '../../../api/types';
import type { SessionMcp } from '../../../session/useSessionMcp';
import { BOT_CARD_WIDTH, CARD_WIDTH, transcriptInset } from '../../../session/overviewModel';
import { BotAvatarPicker } from '../../bots/BotAvatarPicker';
import { BotOverview } from './BotOverview';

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
  auto_compact_on_idle: false,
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
  it('renders clickable avatar, context meter, Bot settings button, schedules, managed sessions, and MCP without inline charter', () => {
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
    expect(html).toContain('h-24 w-24');
    expect(html).not.toContain('id="bot-charter-input"');
    expect(html).not.toMatch(/charter/i);
    expect(html).not.toContain('Track release readiness across every workspace.');
    expect(html).toContain('142k / 200k');
    expect(html).toContain('Compact now');
    expect(html).toContain('whitespace-nowrap');
    expect(html).toContain('General utility model');
    expect(html).toContain('Auto 200k · Keep 5 turns');
    expect(html).toContain('Edit utility model settings');
    expect(html).not.toContain('1h idle');
    expect(html).toContain('Bot settings');
    expect(html).not.toContain('Compactor settings');
    expect(html).not.toContain('id="bot-compactor-prompt"');
    expect(html).not.toContain('Delete bot');
    expect(html).not.toContain('Danger zone');
    expect(html).toContain('Schedules');
    expect(html).toContain('bg-emerald-500/15');
    expect(html).toContain('>Add<');
    expect(html).not.toContain('Daily standup ping');
    expect(html).not.toContain('Every hour');
    expect(html).not.toContain('last succeeded');
    expect(html).toContain('Fix flaky test');
    expect(html).toContain('Audit PR #42');
    expect(html).toContain('Stop Fix flaky test');
    expect(html).toContain('question');
    expect(html).toContain('1/1 connected');
    // The server list is folded until asked for.
    expect(html).not.toContain('local-mahcode');
    expect(html).toContain('bg-shell');
    expect(html).not.toContain('Show all (');
    expect(html).not.toContain('quota buckets');
  });

  it('shows the description under the name, before the status line, only when set', () => {
    const render = (description: string) =>
      renderToStaticMarkup(
        <BotOverview
          api={{} as ApiClient}
          bot={{ ...bot, description }}
          mcp={mcp}
          mode="floating"
          managedSessions={[]}
          initialSchedules={[]}
          actions={{
            onUpdateBot: async () => bot,
            onCompactBot: async () => {
              throw new Error('unused');
            },
            onDeleteBot: async () => undefined,
          }}
        />,
      );

    const html = render('Ships builds and changelogs');
    const descriptionAt = html.indexOf('Ships builds and changelogs');
    expect(html).toContain('line-clamp-2');
    expect(descriptionAt).toBeGreaterThan(html.indexOf('>Release Manager<'));
    expect(html.indexOf(bot.selected_model!)).toBeGreaterThan(descriptionAt);
    expect(render('')).not.toContain('line-clamp-2');
  });

  it('renders quota section when quota is provided and omits it when unavailable or absent', () => {
    const baseProps = {
      api: {} as ApiClient,
      bot,
      mcp,
      mode: 'floating' as const,
      managedSessions,
      initialSchedules: schedules,
      actions: {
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
      },
    };

    const withQuota = renderToStaticMarkup(
      <BotOverview
        {...baseProps}
        quota={{
          provider: 'claude',
          stale: false,
          snapshot: {
            available: true,
            stale: false,
            error: null,
            groups: [
              {
                displayName: 'Claude',
                buckets: [
                  {
                    bucketId: '5h',
                    displayName: '5 hour window',
                    window: '5h',
                    remainingFraction: 0.72,
                    resetTime: '2026-12-22T16:00:00Z',
                  },
                ],
              },
            ],
          },
        }}
      />,
    );
    expect(withQuota).toContain('Claude quota');
    expect(withQuota).toContain('aria-label="Claude quota buckets"');
    expect(withQuota).toContain('fresh');
    expect(withQuota).toContain('28%');

    const withUnavailableQuota = renderToStaticMarkup(
      <BotOverview
        {...baseProps}
        quota={{
          provider: 'claude',
          stale: true,
          snapshot: {
            available: false,
            stale: true,
            error: null,
            groups: [],
          },
        }}
      />,
    );
    expect(withUnavailableQuota).not.toContain('Claude quota');
    expect(withUnavailableQuota).not.toContain('quota buckets');

    const withNullQuota = renderToStaticMarkup(<BotOverview {...baseProps} quota={null} />);
    expect(withNullQuota).not.toContain('quota buckets');
  });

  it('caps inline managed sessions at 5 prioritized by running then recent and shows Show all (N)', () => {
    const sessions: SessionRecord[] = [
      {
        id: 'idle-old',
        project_id: 'p1',
        parent_session_id: null,
        owner_session_id: 'sess-bot-1',
        agent: 'coder',
        title: 'Idle Oldest',
        status: 'idle',
        selected_model: 'm',
        created_at: '2026-12-22T01:00:00Z',
        updated_at: '2026-12-22T01:00:00Z',
      },
      {
        id: 'idle-2',
        project_id: 'p1',
        parent_session_id: null,
        owner_session_id: 'sess-bot-1',
        agent: 'coder',
        title: 'Idle Second',
        status: 'idle',
        selected_model: 'm',
        created_at: '2026-12-22T02:00:00Z',
        updated_at: '2026-12-22T02:00:00Z',
      },
      {
        id: 'idle-3',
        project_id: 'p1',
        parent_session_id: null,
        owner_session_id: 'sess-bot-1',
        agent: 'coder',
        title: 'Idle Third',
        status: 'idle',
        selected_model: 'm',
        created_at: '2026-12-22T03:00:00Z',
        updated_at: '2026-12-22T03:00:00Z',
      },
      {
        id: 'idle-4',
        project_id: 'p1',
        parent_session_id: null,
        owner_session_id: 'sess-bot-1',
        agent: 'coder',
        title: 'Idle Fourth',
        status: 'idle',
        selected_model: 'm',
        created_at: '2026-12-22T04:00:00Z',
        updated_at: '2026-12-22T04:00:00Z',
      },
      {
        id: 'idle-5',
        project_id: 'p1',
        parent_session_id: null,
        owner_session_id: 'sess-bot-1',
        agent: 'coder',
        title: 'Idle Fifth',
        status: 'idle',
        selected_model: 'm',
        created_at: '2026-12-22T05:00:00Z',
        updated_at: '2026-12-22T05:00:00Z',
      },
      {
        id: 'idle-newest',
        project_id: 'p1',
        parent_session_id: null,
        owner_session_id: 'sess-bot-1',
        agent: 'coder',
        title: 'Idle Newest',
        status: 'idle',
        selected_model: 'm',
        created_at: '2026-12-22T06:00:00Z',
        updated_at: '2026-12-22T06:00:00Z',
      },
      {
        id: 'running-early',
        project_id: 'p1',
        parent_session_id: null,
        owner_session_id: 'sess-bot-1',
        agent: 'coder',
        title: 'Running Priority',
        status: 'running',
        selected_model: 'm',
        created_at: '2026-12-22T00:30:00Z',
        updated_at: '2026-12-22T00:30:00Z',
      },
    ];

    const html = renderToStaticMarkup(
      <BotOverview
        api={{} as ApiClient}
        bot={bot}
        mcp={mcp}
        mode="floating"
        managedSessions={sessions}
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
        }}
      />,
    );

    expect(html).toContain('Running Priority');
    expect(html).toContain('Idle Newest');
    expect(html).toContain('Idle Fifth');
    expect(html).toContain('Idle Fourth');
    expect(html).toContain('Idle Third');
    expect(html).not.toContain('Idle Second');
    expect(html).not.toContain('Idle Oldest');
    expect(html).toContain('Show all (7)');
    expect(html).toContain('1 running');
  });

  it('shows compacting ring, badge, and Compacting… label when compacting prop is true', () => {
    const html = renderToStaticMarkup(
      <BotOverview
        api={{} as ApiClient}
        bot={bot}
        mcp={mcp}
        mode="floating"
        managedSessions={[]}
        initialSchedules={[]}
        compacting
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
        }}
      />,
    );

    expect(html).toContain('data-bot-state="compacting"');
    expect(html).toContain('data-bot-compacting="true"');
    expect(html).toContain('bot-compacting-ring');
    expect(html).toContain('Compacting…');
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
    expect(html).toContain('grid-cols-[repeat(auto-fill,minmax(72px,1fr))]');
    expect(html).toContain('aspect-square w-full');
    expect(html).toContain('h-full w-full');
    expect(html).toContain('Sky Sphere');
  });

  it('always uses the 96px rounded profile avatar and mood for retired and current ids', () => {
    const actions = {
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
    };

    const retiredHtml = renderToStaticMarkup(
      <BotOverview
        api={{} as ApiClient}
        bot={{ ...bot, icon: 'avatar:3' }}
        mcp={mcp}
        mode="floating"
        managedSessions={[]}
        actions={actions}
      />,
    );
    expect(retiredHtml).toContain('bot-avatar-host');
    expect(retiredHtml).toContain('h-24 w-24');
    expect(retiredHtml).toContain('rounded-2xl');
    expect(retiredHtml).toContain('sky-sphere.webp');

    const currentHtml = renderToStaticMarkup(
      <BotOverview
        api={{} as ApiClient}
        bot={{ ...bot, icon: 'avatar:201', status: 'running' }}
        mcp={mcp}
        mode="floating"
        managedSessions={[]}
        actions={actions}
      />,
    );
    expect(currentHtml).toContain('bot-avatar-host');
    expect(currentHtml).toContain('h-24 w-24');
    expect(currentHtml).toContain('rounded-2xl');
    expect(currentHtml).toContain('data-bot-mood="thinking"');
  });

  it('shows the progress card and disables Compact button while compacting', () => {
    const html = renderToStaticMarkup(
      <BotOverview
        api={{} as ApiClient}
        bot={bot}
        mcp={mcp}
        mode="floating"
        managedSessions={[]}
        isCompacting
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
        }}
      />,
    );
    expect(html).toContain('data-testid="compaction-card"');
    expect(html).not.toContain('chat is locked');
    expect(html).toContain('Compacting…');
    expect(html).toContain('disabled=""');
  });

  it('shows compacting avatar state and disables Compact now while bot.compacting is true', () => {
    const compactingBot: BotView = { ...bot, compacting: true };
    const html = renderToStaticMarkup(
      <BotOverview
        api={{} as ApiClient}
        bot={compactingBot}
        mcp={mcp}
        mode="floating"
        managedSessions={[]}
        actions={{
          onUpdateBot: async () => compactingBot,
          onCompactBot: async () => ({
            checkpoint_id: null,
            summary: null,
            compactor_model: null,
            kept_tail_messages: 4,
            compacted_messages: 0,
            noop: true,
          }),
          onDeleteBot: async () => undefined,
        }}
      />,
    );
    expect(html).toContain('data-compacting="true"');
    expect(html).toContain('Compacting…');
    expect(html).toContain('disabled=""');
  });

  it('displays post-compaction context tokens when a latest checkpoint exists', () => {
    const compactedBot: BotView = {
      ...bot,
      context_tokens: 24_000,
      latest_checkpoint: {
        id: 'cp-1',
        bot_id: bot.id,
        session_id: bot.session_id,
        summary: 'Summary',
        tail_start_message_id: 'u2',
        divider_message_id: 'd1',
        compactor_model: 'openai/test',
        context_tokens_before: 208_029,
        pending_external_seed: true,
        created_at: 2,
      },
    };
    const html = renderToStaticMarkup(
      <BotOverview
        api={{} as ApiClient}
        bot={compactedBot}
        mcp={mcp}
        mode="floating"
        managedSessions={[]}
        initialSchedules={[]}
        actions={{
          onUpdateBot: async () => compactedBot,
          onCompactBot: async () => ({
            checkpoint_id: 'cp-1',
            summary: 'Summary',
            compactor_model: 'openai/test',
            kept_tail_messages: 4,
            compacted_messages: 10,
            noop: false,
          }),
          onDeleteBot: async () => undefined,
        }}
      />,
    );

    expect(html).toContain('24k / 200k');
    expect(html).not.toContain('208k / 200k');
  });

  it('shows the Bot Context row only while the bot keeps a context', () => {
    const botContext = {
      botId: bot.id,
      data: null,
      loading: true,
      error: null,
      progress: null,
      revision: 0,
      refresh: () => undefined,
      markUpdating: () => undefined,
    };
    const render = (context_enabled: boolean) =>
      renderToStaticMarkup(
        <BotOverview
          api={{} as ApiClient}
          bot={{ ...bot, context_enabled }}
          mcp={mcp}
          mode="floating"
          managedSessions={[]}
          actions={{ onUpdateBot: async () => bot, onCompactBot: async () => { throw new Error("unused"); }, onDeleteBot: async () => undefined }}
          botContext={botContext}
        />,
      );
    expect(render(true)).toContain('Open Bot Context');
    expect(render(false)).not.toContain('Bot Context');
  });

  it('shows 1h idle tag in summary row when auto_compact_on_idle is enabled', () => {
    const idleBot: BotView = { ...bot, auto_compact_on_idle: true };
    const overviewHtml = renderToStaticMarkup(
      <BotOverview
        api={{} as ApiClient}
        bot={idleBot}
        mcp={mcp}
        mode="floating"
        managedSessions={[]}
        initialSchedules={[]}
        actions={{
          onUpdateBot: async () => idleBot,
          onCompactBot: async () => ({
            checkpoint_id: null,
            summary: null,
            compactor_model: null,
            kept_tail_messages: 4,
            compacted_messages: 0,
            noop: true,
          }),
          onDeleteBot: async () => undefined,
        }}
      />,
    );
    expect(overviewHtml).toContain('Auto 200k · 1h idle · Keep 5 turns');
  });

  it('keeps the Compacting button clickable to inspect live compaction when onOpenCompaction is provided', () => {
    const html = renderToStaticMarkup(
      <BotOverview
        api={{} as ApiClient}
        bot={{ ...bot, compacting: true }}
        mcp={mcp}
        mode="floating"
        managedSessions={managedSessions}
        initialSchedules={schedules}
        onOpenCompaction={() => undefined}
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
      />,
    );
    expect(html).toContain('aria-label="Inspect live compaction"');
    expect(html).not.toContain('disabled=""');
    expect(html).toContain('Compacting');
  });
});
