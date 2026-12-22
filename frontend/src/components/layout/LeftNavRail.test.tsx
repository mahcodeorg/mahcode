import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vitest';
import { LeftNavRail } from './LeftNavRail';

describe('LeftNavRail', () => {
  it('renders Automations, Memories, and Settings icons with accessible labels and tooltips', () => {
    const html = renderToStaticMarkup(
      <LeftNavRail
        onOpenAutomations={vi.fn()}
        onOpenMemories={vi.fn()}
        onOpenSettings={vi.fn()}
      />,
    );

    expect(html).toContain('aria-label="Primary navigation"');
    expect(html).toContain('aria-label="Automations"');
    expect(html).toContain('title="Automations"');
    expect(html).toContain('aria-label="Memories"');
    expect(html).toContain('title="Memories"');
    expect(html).toContain('aria-label="Settings"');
    expect(html).toContain('title="Settings"');
    expect(html).not.toContain('aria-current="page"');
  });

  it('marks the active panel button with aria-current="page" and an accent indicator', () => {
    const html = renderToStaticMarkup(
      <LeftNavRail
        memoriesActive
        onOpenAutomations={vi.fn()}
        onOpenMemories={vi.fn()}
        onOpenSettings={vi.fn()}
      />,
    );

    expect(html.match(/aria-current="page"/g)).toHaveLength(1);
    expect(html).toContain('bg-accent');
  });

  it('supports active state on Automations and Settings', () => {
    const autoHtml = renderToStaticMarkup(
      <LeftNavRail
        automationsActive
        onOpenAutomations={vi.fn()}
        onOpenMemories={vi.fn()}
        onOpenSettings={vi.fn()}
      />,
    );
    expect(autoHtml.match(/aria-current="page"/g)).toHaveLength(1);

    const settingsHtml = renderToStaticMarkup(
      <LeftNavRail
        settingsActive
        onOpenAutomations={vi.fn()}
        onOpenMemories={vi.fn()}
        onOpenSettings={vi.fn()}
      />,
    );
    expect(settingsHtml.match(/aria-current="page"/g)).toHaveLength(1);
  });
});
