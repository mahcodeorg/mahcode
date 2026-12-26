import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import type { BotView, PermissionInfo } from '../../api/bots';
import { BotSettingsForm } from '../session/overview/BotSettingsModal';
import { DeleteFolderChoice } from '../session/overview/DeleteFolderChoice';
import { BotsSidebarView } from '../sidebar/BotsSidebarView';
import { BlockedAttempts } from '../session/overview/PersonalBotRows';
import { PermissionSwitches, COMMANDS_NOTE, LOCK_LABEL, NEEDS_UNLOCK_NOTE, UNLOCK_WARNING } from './PermissionSwitches';
import { togglePermission } from './permissionState';
import { botsOfKind, personalProjects } from './personalProjects';

const info = (key: PermissionInfo['key'], extra: Partial<PermissionInfo> = {}): PermissionInfo => ({
  key,
  label: key,
  help: `${key} help`,
  default: false,
  requires: null,
  note: null,
  ...extra,
});

const items = [
  info('files'),
  info('files_elsewhere', { requires: 'files' }),
  info('commands'),
  info('web', { note: 'This engine cannot switch off its web search.' }),
];

const bot = (id: string, kind: 'project' | 'personal'): BotView =>
  ({
    id,
    kind,
    project_id: `p-${id}`,
    session_id: `s-${id}`,
    name: `Bot ${id}`,
    icon: 'bot',
    color: 'purple',
    instructions: '',
    folder: kind === 'personal' ? `/home/u/mahcode-bots/${id}` : null,
    folder_created: kind === 'personal',
    status: 'idle',
    created_at: 1,
  }) as unknown as BotView;

const byProject = new Map([
  ['p-a', [bot('a', 'project')]],
  ['p-b', [bot('b', 'personal')]],
]);

describe('personal bot lookups', () => {
  it('rebuilds a project only for personal bots', () => {
    const projects = personalProjects([...byProject.values()].flat());
    expect(projects.map((p) => [p.id, p.path])).toEqual([['p-b', '/home/u/mahcode-bots/b']]);
  });

  it('splits the sidebar tabs by kind', () => {
    expect([...botsOfKind(byProject, true).keys()]).toEqual(['p-b']);
    expect([...botsOfKind(byProject, false).keys()]).toEqual(['p-a']);
  });

  it('lists personal bots under their own heading', () => {
    const html = renderToStaticMarkup(
      <BotsSidebarView
        personal
        projects={personalProjects([...byProject.values()].flat())}
        botsByProject={byProject}
      />,
    );
    expect(html).toContain('Personal bots');
    expect(html).toContain('Bot b');
    expect(html).not.toContain('data-bot-id="a"');
  });

  it('offers to create the first one', () => {
    const html = renderToStaticMarkup(
      <BotsSidebarView personal projects={[]} onCreatePersonalBot={() => undefined} />,
    );
    expect(html).toContain('No personal bots yet');
    expect(html).toContain('New personal bot');
  });
});

describe('permission switches', () => {
  it('turns off what depends on a switched-off permission', () => {
    const next = togglePermission({ files: true, files_elsewhere: true }, items, 'files', false);
    expect(next).toEqual({ files: false, files_elsewhere: false });
  });

  it('says what commands and the engine cannot hold', () => {
    const html = renderToStaticMarkup(
      <PermissionSwitches items={items} value={{ files: true, files_elsewhere: true, commands: true }} onChange={() => undefined} />,
    );
    expect(html).toContain(COMMANDS_NOTE);
    expect(html).toContain('cannot switch off its web search');
  });
});

describe('personal bot settings', () => {
  const settings = (tab: 'general' | 'permissions') =>
    renderToStaticMarkup(
      <BotSettingsForm
        bot={{ ...bot('b', 'personal'), telegram_enabled: false, keep_recent_turns: 3 }}
        models={[]}
        initialTab={tab}
        defaultConfirmDelete
        onSave={() => undefined}
        onDelete={() => undefined}
        onClose={() => undefined}
      />,
    );

  it('has a permissions page and no Telegram page', () => {
    const html = settings('permissions');
    expect(html).toContain('Permissions');
    expect(html).not.toContain('Telegram');
    expect(html).toContain('/home/u/mahcode-bots/b');
  });

  it('keeps the folder unless asked, and only offers to delete one it made', () => {
    expect(settings('general')).toContain('Also delete the folder');
    const existing = renderToStaticMarkup(
      <DeleteFolderChoice folder="/home/u/docs" canDelete={false} checked={false} onChange={() => undefined} />,
    );
    expect(existing).toContain('Its files are kept');
    expect(existing).not.toContain('type="checkbox"');
  });
});

describe('the folder lock', () => {
  const all = [...items, info('mahcode', { needs_unlock: true })];
  const render = (value: Record<string, boolean>) =>
    renderToStaticMarkup(<PermissionSwitches items={all} value={value} onChange={() => undefined} />);

  it('is shown as a lock that is on by default', () => {
    const html = render({ files: true, mahcode: true });
    expect(html).toContain(LOCK_LABEL);
    expect(html).toMatch(/id="bot-permission-files_elsewhere"[^>]*checked=""/);
    expect(html).not.toContain(UNLOCK_WARNING);
    expect(html).not.toContain(COMMANDS_NOTE);
  });

  it('keeps the stored switches that need it off, and says so', () => {
    const html = render({ files: true, mahcode: true });
    expect(html).toContain(NEEDS_UNLOCK_NOTE);
    expect(html).toMatch(/id="bot-permission-mahcode"[^>]*disabled=""[^>]*checked=""/);
  });

  it('warns while unlocked', () => {
    const html = render({ files: true, files_elsewhere: true, commands: true });
    expect(html).toContain(UNLOCK_WARNING);
    expect(html).toContain(COMMANDS_NOTE);
    expect(html).not.toContain(NEEDS_UNLOCK_NOTE);
  });

  it('says that details are hidden when the daemon leaves them out', () => {
    const html = renderToStaticMarkup(
      <BlockedAttempts items={[{ at: '2026-12-25T10:00:00Z', tool: 'read', detail: '' }]} />,
    );
    expect(html).toContain('read');
    expect(html).toContain('Details are hidden while the chat is private.');
  });

  it('lists what was refused', () => {
    const html = renderToStaticMarkup(
      <BlockedAttempts items={[{ at: '2026-12-25T10:00:00Z', tool: 'read', detail: '/home/u/.ssh' }]} />,
    );
    expect(html).toContain('Refused by the lock');
    expect(html).toContain('/home/u/.ssh');
  });
});
