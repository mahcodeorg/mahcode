import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vitest';
import { LeftNavRail, type LeftNavRailProps } from './LeftNavRail';

const render = (active: Partial<LeftNavRailProps> = {}) =>
  renderToStaticMarkup(
    <LeftNavRail onOpenAutomations={vi.fn()} onOpenMemories={vi.fn()} onOpenSettings={vi.fn()} {...active} />,
  );

/** The markup of one rail button, by accessible name. */
const button = (html: string, name: string) =>
  html.match(new RegExp(`<button[^>]*aria-label="${name}".*?</button>`))?.[0] ?? '';

const NAMES = ['Automations', 'Memories', 'Settings'];

describe('LeftNavRail', () => {
  it('renders icon-only buttons with full accessible names and a plain tooltip', () => {
    const html = render();
    expect(html).toContain('aria-label="Primary navigation"');
    for (const name of NAMES) {
      expect(button(html, name)).toMatch(new RegExp(`role="tooltip"[^>]*>${name}</span>`));
    }
    expect(html).not.toContain('>Auto<');
    expect(html).not.toContain('title="');
    expect(html).not.toContain('aria-current="page"');
  });

  it('keeps idle icons neutral, with 40px targets and visible keyboard focus', () => {
    const html = render();
    for (const name of NAMES) {
      const markup = button(html, name);
      expect(markup).toContain('h-10 w-10');
      expect(markup).toContain('text-muted');
      expect(markup).toContain('group-focus-visible:ring-2');
      expect(markup).toContain('group-focus-visible:opacity-100');
      expect(markup).toContain('motion-reduce:transition-none');
      expect(markup).not.toContain('bg-accent');
    }
    expect(html).not.toMatch(/(sky|violet|amber)-\d/);
  });

  it.each([
    ['automationsActive', 'Automations'],
    ['memoriesActive', 'Memories'],
    ['settingsActive', 'Settings'],
  ] as const)('marks %s with aria-current, an edge bar and the accent', (prop, name) => {
    const html = render({ [prop]: true });
    expect(html.match(/aria-current="page"/g)).toHaveLength(1);
    const markup = button(html, name);
    expect(markup).toContain('aria-current="page"');
    expect(markup).toContain('w-[3px] rounded-r-full bg-accent');
    expect(markup).toContain('text-accent');
    expect(html.match(/w-\[3px\]/g)).toHaveLength(1);
  });
});
