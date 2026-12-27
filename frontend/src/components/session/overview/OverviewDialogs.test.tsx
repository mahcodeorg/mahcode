// @vitest-environment happy-dom
import { act, createRef, useState } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { BotView } from '../../../api/bots';
import type { ApiClient } from '../../../api/http';
import type { SessionRecord } from '../../../api/types';
import type { TranscriptItem } from '../../../session/state';
import { BotSettingsModal, type BotSettingsTab } from './BotSettingsModal';
import { useSessionOverview } from './SessionOverview';

const bot = {
  id: 'bot-1',
  project_id: 'p1',
  session_id: 'sess-bot-1',
  name: 'Release Manager',
  icon: 'shield',
  color: 'purple',
  instructions: 'Track releases.',
  compactor_model: null,
  auto_compact_tokens: 200_000,
  auto_compact_on_idle: false,
  keep_recent_turns: 5,
  context_enabled: true,
  status: 'idle',
  context_tokens: 1000,
  selected_model: null,
} as BotView;

const workers = Array.from({ length: 7 }, (_, i) => ({
  id: `worker-${i}`,
  owner_session_id: 'sess-bot-1',
  title: `Worker ${i}`,
  status: 'idle',
  updated_at: '2026-12-22T11:00:00Z',
})) as SessionRecord[];

const api = {
  listSessionMcp: () => Promise.resolve([]),
  getHandoffModel: () => Promise.resolve({ model: null }),
  listAutomations: () => Promise.resolve([]),
  workspaceClient: () => ({
    request: () =>
      Promise.resolve({
        enabled: true,
        building: false,
        version: 1,
        updated_at: null,
        last_attempt_at: null,
        last_error: null,
        updating: false,
        pending_messages: 0,
        rendered: '',
        rendered_chars: 0,
        budget_chars: 4000,
        items: [],
      }),
  }),
} as unknown as ApiClient;

const actions = {
  onUpdateBot: vi.fn(() => Promise.resolve(bot)),
  onCompactBot: vi.fn(),
  onDeleteBot: vi.fn(),
};

const columnRef = createRef<HTMLElement>();
const noItems: TranscriptItem[] = [];
const editItem = {
  kind: 'assistant',
  key: 'm',
  messageId: 'm',
  content: '',
  tools: [{ callId: 'e1', name: 'edit', args: { path: 'a.ts', old_string: 'one', new_string: 'two' }, completed: true }],
} as unknown as TranscriptItem;

/** Mirrors `SessionPane`: it owns the settings modal and renders the overview's dialogs. */
function Harness({ items = noItems, plain = false }: { items?: TranscriptItem[]; plain?: boolean }) {
  const [settingsTab, setSettingsTab] = useState<BotSettingsTab | null>(null);
  const overview = useSessionOverview({
    api,
    serverId: 's',
    sessionId: 'sess-bot-1',
    items,
    columnRef,
    onOpenChild: () => undefined,
    attachedSessions: workers,
    bot: plain ? null : bot,
    botActions: actions,
    onOpenBotSettings: setSettingsTab,
  });
  return (
    <>
      {overview.headerButton}
      {overview.dialogs}
      <BotSettingsModal
        open={settingsTab !== null}
        bot={bot}
        models={[]}
        api={api}
        botId={bot.id}
        projectId={bot.project_id}
        initialTab={settingsTab ?? 'general'}
        onSave={() => undefined}
        onClose={() => setSettingsTab(null)}
      />
    </>
  );
}

let root: Root;

const find = (selector: string) => document.querySelector<HTMLElement>(selector);
const dialog = (label: string) => find(`[role="dialog"][aria-label="${label}"]`);
const overviewPopover = () => dialog('Session overview');

function button(text: string): HTMLElement {
  const match = [...document.querySelectorAll('button')].find(
    (b) => b.getAttribute('aria-label') === text || b.textContent?.trim() === text,
  );
  if (!match) throw new Error(`no button "${text}"`);
  return match;
}

/** A tap as the browser delivers it: pointerdown (what popovers watch), then click. */
async function tap(el: Element) {
  await act(async () => {
    el.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true }));
    (el as HTMLElement).click();
  });
}

async function openOverview() {
  await tap(button('Session overview'));
  expect(overviewPopover()).not.toBeNull();
}

beforeEach(async () => {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true);
  const host = document.body.appendChild(document.createElement('div'));
  root = createRoot(host);
  await act(async () => root.render(<Harness />));
});

afterEach(async () => {
  await act(async () => root.unmount());
  document.body.innerHTML = '';
  vi.unstubAllGlobals();
});

describe('dialogs opened from the overview popover', () => {
  it.each([
    ['Bot settings', 'Bot settings'],
    ['Change bot avatar', 'Bot settings'],
    ['Show all (7)', 'Release Manager managed sessions'],
    ['Add', 'New schedule'],
    ['Open Bot Context', 'Bot Context'],
  ])('%s closes the popover and keeps its dialog through taps inside it', async (trigger, label) => {
    await openOverview();
    await tap(button(trigger));
    expect(overviewPopover()).toBeNull();
    const opened = dialog(label);
    expect(opened).not.toBeNull();

    const field = opened!.querySelector('input, textarea') ?? opened!.querySelector('h2')!;
    await tap(field);
    expect(dialog(label)).toBe(opened);
  });

  it('closes cleanly and lets the overview open again', async () => {
    await openOverview();
    await tap(button('Show all (7)'));
    await tap(button('Close'));
    expect(dialog('Release Manager managed sessions')).toBeNull();
    await openOverview();
  });

  it('clicking the Schedules summary row opens Bot settings on the Schedules tab', async () => {
    await openOverview();
    const schedulesRow = [...overviewPopover()!.querySelectorAll('button')].find((b) =>
      b.getAttribute('title') === 'Manage schedules in Bot settings',
    );
    expect(schedulesRow).toBeDefined();
    await tap(schedulesRow!);
    expect(overviewPopover()).toBeNull();
    const opened = dialog('Bot settings');
    expect(opened).not.toBeNull();
    expect(opened!.querySelector('[data-section="schedules"]')).not.toBeNull();
  });

  it('Escape closes a popover inside settings before settings itself', async () => {
    await openOverview();
    await tap(button('Bot settings'));
    await tap(button('Utility model'));
    const radios = dialog('Bot settings')!.querySelectorAll<HTMLInputElement>('input[type="radio"]');
    await tap(radios[radios.length - 1]!);
    const picker = dialog('Bot settings')!.querySelector<HTMLElement>('[aria-haspopup]')!;
    await tap(picker);
    const dialogs = () => document.querySelectorAll('[role="dialog"]').length;
    expect(dialogs()).toBe(2);

    const escape = () =>
      act(async () => {
        document.activeElement!.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
      });
    await escape();
    expect(dialogs()).toBe(1);
    expect(dialog('Bot settings')).not.toBeNull();
    await escape();
    expect(dialogs()).toBe(0);
  });
});

describe('file diff opened from the generic overview popover', () => {
  it('outlives the popover', async () => {
    await act(async () => root.render(<Harness items={[editItem]} plain />));
    await openOverview();
    const changes = [...overviewPopover()!.querySelectorAll('button')].find((b) => b.textContent?.startsWith('Changes'))!;
    await tap(changes);
    await tap(button('Inspect diff for a.ts'));
    expect(overviewPopover()).toBeNull();
    const opened = dialog('a.ts');
    expect(opened).not.toBeNull();
    await tap(opened!.querySelector('h2')!);
    expect(dialog('a.ts')).toBe(opened);
  });
});
