import { renderToStaticMarkup } from 'react-dom/server';
import { afterAll, describe, expect, it, vi } from 'vitest';
import { DEFAULT_UI_PREFS } from '../../api/uiState';
import { SettingsDialog, type SettingsDialogProps } from './SettingsDialog';
import { Notice, SettingsGroup } from './SettingsParts';
import { formatKeys } from './sections/KeyboardSection';

// Shortcut labels follow the browser's system: pin a non-Mac one. Hoisted above
// the imports because GeneralSection builds its send-key label at module load.
vi.hoisted(() => {
  vi.stubGlobal('navigator', { platform: 'Linux x86_64', userAgent: '' });
});
afterAll(() => vi.unstubAllGlobals());

const SERVER = { id: 'srv-1', name: 'Local', baseUrl: 'http://127.0.0.1:4040' };

function render(extra: Partial<SettingsDialogProps> = {}) {
  return renderToStaticMarkup(
    <SettingsDialog server={SERVER} version="0.1.0" connection="open" onClose={vi.fn()} onManageServers={vi.fn()} {...extra} />,
  );
}

describe('SettingsDialog', () => {
  it('renders the grouped nav with General active by default', () => {
    const html = render();
    for (const heading of ['App', 'Agents', 'Daemon', 'About']) expect(html).toContain(heading);
    for (const label of ['General', 'Appearance', 'Keyboard', 'Models &amp; providers', 'Utility models', 'Permissions', 'Automations', 'MCP servers', 'Server', 'Devices &amp; relay', 'Quota']) {
      expect(html).toContain(label);
    }
    expect(html).not.toContain('>Memory</button>');
    expect(html).toContain('aria-current="page"');
    expect(html).toContain('rounded-r-full bg-accent');
    expect(html).toContain('bg-violet-500/15');
    expect(html).toContain('bg-indigo-500/15');
    expect(html).toContain('bg-emerald-500/15');
    expect(html).toContain('Input Box');
    expect(html).toContain('Send message');
    expect(html).toContain('Ctrl+Enter');
    expect(html).toContain('max-w-[760px]');
  });

  it('opens a requested section and exposes synced sidebar prefs', () => {
    const html = render({ initialSection: 'appearance', ui: { prefs: DEFAULT_UI_PREFS, update: vi.fn() } });
    expect(html).toContain('Theme');
    expect(html).toContain('Group by');
    expect(html).toContain('Show archived');
  });

  it('renders the keyboard section from the shortcut map', () => {
    const html = render({ initialSection: 'keyboard' });
    expect(html).toContain('Command palette');
    expect(formatKeys('Mod+K', true)).toBe('Cmd+K');
    expect(formatKeys('Mod+K', false)).toBe('Ctrl+K');
  });

  it('keeps utility models off Models & providers and gives them their own page', () => {
    const models = render({ initialSection: 'models' });
    expect(models).not.toContain('New personal bots use');
    expect(models).not.toContain('Why it matters');
    const html = render({ initialSection: 'utility' });
    for (const text of ['Why it matters', 'Defaults for new bots', 'New project bots use', 'New personal bots use']) {
      expect(html).toContain(text);
    }
    expect(html.indexOf('>General</h3>')).toBeGreaterThan(0);
    expect(html.indexOf('>Private</h3>')).toBeGreaterThan(html.indexOf('>General</h3>'));
    expect(html).toContain('Never uses General.');
  });

  it('uses centered tonal surfaces without harsh borders or dashed callouts', () => {
    const html = render({ initialSection: 'appearance', ui: { prefs: DEFAULT_UI_PREFS, update: vi.fn() } });
    expect(html).toContain('items-center justify-center');
    expect(html).toContain('sm:max-w-[1040px]');
    expect(html).toContain('aria-label="Filter settings"');
    expect(html).toContain('data-section="appearance"');
    expect(html).toContain('settings-section-enter');

    const groupHtml = renderToStaticMarkup(<SettingsGroup title="Example"><div>Row</div></SettingsGroup>);
    expect(groupHtml).toContain('rounded-2xl');
    expect(groupHtml).toContain('divide-fg/[0.055]');
    expect(groupHtml).not.toContain('divide-border');

    const noticeHtml = renderToStaticMarkup(<Notice>Subtle note</Notice>);
    expect(noticeHtml).toContain('ring-fg/[0.06]');
    expect(noticeHtml).not.toContain('border-dashed');
  });
});
