import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vitest';
import { LeftNavRail } from './LeftNavRail';
import type { ServerTab } from './sidebar/serverTabModel';

const makeTab = (over: Partial<ServerTab>): ServerTab => ({
  id: 'local',
  name: 'Local',
  relay: false,
  active: true,
  status: 'connected',
  shortcut: 1,
  title: 'Local — ⌘1 · connected',
  ...over,
});

describe('LeftNavRail', () => {
  it('renders Automations, Memories, and Settings buttons with accessible labels, micro-labels, and hover cards', () => {
    const html = renderToStaticMarkup(
      <LeftNavRail
        onOpenAutomations={vi.fn()}
        onOpenMemories={vi.fn()}
        onOpenSettings={vi.fn()}
      />,
    );

    expect(html).toContain('aria-label="Primary navigation"');
    expect(html).toContain('w-16');

    expect(html).toContain('aria-label="Automations"');
    expect(html).toContain('aria-label="Memories"');
    expect(html).toContain('aria-label="Settings"');
    expect(html).not.toContain('title="');
    expect(html).not.toContain('aria-current="page"');

    // Concise micro-labels visible under icons before hovering
    expect(html).toContain('>Auto<');
    expect(html).toContain('>Memory<');
    expect(html).toContain('>Settings<');

    // Instant hover tooltip card titles and descriptions
    expect(html).toContain('role="tooltip"');
    expect(html).toContain('Scheduled tasks &amp; reminders');
    expect(html).toContain('Long-term notes &amp; context');
    expect(html).toContain('Providers, theme &amp; daemon');
  });

  it('marks the active panel button with aria-current="page" and a matching left accent bar', () => {
    const autoHtml = renderToStaticMarkup(
      <LeftNavRail
        automationsActive
        onOpenAutomations={vi.fn()}
        onOpenMemories={vi.fn()}
        onOpenSettings={vi.fn()}
      />,
    );
    expect(autoHtml.match(/aria-current="page"/g)).toHaveLength(1);
    expect(autoHtml).toContain('bg-sky-500');

    const memoriesHtml = renderToStaticMarkup(
      <LeftNavRail
        memoriesActive
        onOpenAutomations={vi.fn()}
        onOpenMemories={vi.fn()}
        onOpenSettings={vi.fn()}
      />,
    );
    expect(memoriesHtml.match(/aria-current="page"/g)).toHaveLength(1);
    expect(memoriesHtml).toContain('bg-violet-500');

    const settingsHtml = renderToStaticMarkup(
      <LeftNavRail
        settingsActive
        onOpenAutomations={vi.fn()}
        onOpenMemories={vi.fn()}
        onOpenSettings={vi.fn()}
      />,
    );
    expect(settingsHtml.match(/aria-current="page"/g)).toHaveLength(1);
    expect(settingsHtml).toContain('bg-amber-500');
  });

  it('uses distinct theme-aware accent tiles and reduced-motion-safe hover cards', () => {
    const html = renderToStaticMarkup(
      <LeftNavRail
        onOpenAutomations={vi.fn()}
        onOpenMemories={vi.fn()}
        onOpenSettings={vi.fn()}
      />,
    );

    expect(html).toContain('bg-sky-500/[0.12]');
    expect(html).toContain('bg-violet-500/[0.12]');
    expect(html).toContain('bg-amber-500/[0.12]');
    expect(html).toContain('dark:text-sky-400');
    expect(html).toContain('dark:text-violet-400');
    expect(html).toContain('dark:text-amber-400');
    expect(html).toContain('motion-reduce:transition-none');
    expect(html).toContain('group-hover:opacity-100');
    expect(html).toContain('group-focus-visible:opacity-100');
  });

  it('renders the Connections button above Auto with active server label, status dot, and menu trigger', () => {
    const html = renderToStaticMarkup(
      <LeftNavRail
        connections={{
          tabs: [
            makeTab({ id: 'a', name: 'Linux', active: true, status: 'connected', relay: false }),
            makeTab({ id: 'b', name: 'macOS', active: false, status: 'idle', relay: true, shortcut: 2 }),
          ],
          mac: true,
          onSelect: vi.fn(),
          onAddServer: vi.fn(),
          onPair: vi.fn(),
          onManage: vi.fn(),
        }}
        onOpenAutomations={vi.fn()}
        onOpenMemories={vi.fn()}
        onOpenSettings={vi.fn()}
      />,
    );

    const connIdx = html.indexOf('aria-label="Connections · Linux"');
    const sepIdx = html.indexOf('role="separator"');
    const autoIdx = html.indexOf('aria-label="Automations"');
    expect(connIdx).toBeGreaterThan(-1);
    expect(sepIdx).toBeGreaterThan(connIdx);
    expect(autoIdx).toBeGreaterThan(sepIdx);

    expect(html).toContain('aria-haspopup="menu"');
    expect(html).toContain('aria-expanded="false"');
    expect(html).toContain('bg-emerald-500/[0.12]');
    expect(html).toContain('bg-success');
    expect(html).toContain('max-w-[56px] truncate');
    expect(html).toContain('>Linux<');
    expect(html).toContain('>Local<');
    expect(html).toContain('Switch or manage connections · 2 servers');
  });

  it('falls back to Hosts label and idle dot when no active server tab is present', () => {
    const html = renderToStaticMarkup(
      <LeftNavRail
        connections={{
          tabs: [],
          mac: false,
          onSelect: vi.fn(),
          onAddServer: vi.fn(),
          onPair: vi.fn(),
          onManage: vi.fn(),
        }}
        onOpenAutomations={vi.fn()}
        onOpenMemories={vi.fn()}
        onOpenSettings={vi.fn()}
      />,
    );

    expect(html).toContain('aria-label="Connections"');
    expect(html).toContain('>Hosts<');
    expect(html).toContain('bg-faint/60');
    expect(html).toContain('Switch or manage connections');
  });
});
