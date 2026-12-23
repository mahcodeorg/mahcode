import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vitest';
import { LeftNavRail } from './LeftNavRail';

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
    expect(html).not.toContain('Connections');
    expect(html).not.toContain('role="separator"');
  });
});
