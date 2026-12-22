import { Palette, SlidersHorizontal } from 'lucide-react';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vitest';
import { SettingsShell, type SettingsNavGroup } from './SettingsShell';

type TestId = 'one' | 'two';

const GROUPS: SettingsNavGroup<TestId>[] = [
  {
    heading: 'Primary',
    items: [
      {
        id: 'one',
        label: 'First',
        icon: Palette,
        iconClass: 'bg-violet-500/15 text-violet-600 ring-violet-500/25',
        badge: <span>2</span>,
      },
      {
        id: 'two',
        label: 'Second',
        icon: SlidersHorizontal,
        iconClass: 'bg-amber-500/15 text-amber-600 ring-amber-500/25',
      },
    ],
  },
];

describe('SettingsShell', () => {
  it('renders default tonal dialog frame, eyebrow, sidebarTop, and active indicator', () => {
    const html = renderToStaticMarkup(
      <SettingsShell
        ariaLabel="Preferences"
        header={<span>Prefs</span>}
        groups={GROUPS}
        activeId="one"
        onSelect={vi.fn()}
        onClose={vi.fn()}
        sidebarTop={<input aria-label="Search prefs" />}
        showEyebrow
      >
        <div>Body content</div>
      </SettingsShell>,
    );

    expect(html).toContain('role="dialog"');
    expect(html).toContain('aria-label="Preferences"');
    expect(html).toContain('aria-label="Preferences sections"');
    expect(html).toContain('sm:max-w-[1040px]');
    expect(html).toContain('md:w-60');
    expect(html).toContain('bg-panel shadow-2xl ring-1 ring-fg/[0.08]');
    expect(html).toContain('aria-label="Search prefs"');
    expect(html).toContain('rounded-r-full bg-accent');
    expect(html).toContain('aria-current="page"');
    expect(html).toContain('settings-section-enter');
    expect(html).toContain('data-section="one"');
    expect(html).toContain('Primary');
    expect(html).toContain('Body content');
  });

  it('supports compact size, narrow sidebar, footer slot, and form mode', () => {
    const html = renderToStaticMarkup(
      <SettingsShell
        ariaLabel="Item settings"
        header={<span>Item</span>}
        groups={[{ items: GROUPS[0]!.items }]}
        activeId="two"
        onSelect={vi.fn()}
        onClose={vi.fn()}
        size="compact"
        sidebarWidth="sm"
        onSubmit={vi.fn()}
        footer={<button type="submit">Save</button>}
        contentClassName="max-w-[640px]"
      >
        <div>Form fields</div>
      </SettingsShell>,
    );

    expect(html).toContain('<form');
    expect(html).toContain('sm:max-w-[880px]');
    expect(html).toContain('md:w-56');
    expect(html).toContain('max-w-[640px]');
    expect(html).toContain('border-t border-fg/[0.06] bg-fg/[0.015]');
    expect(html).toContain('>Save<');
  });

  it('renders emptyNav when groups are empty', () => {
    const html = renderToStaticMarkup(
      <SettingsShell
        ariaLabel="Empty"
        header={<span>Empty</span>}
        groups={[]}
        activeId="one"
        onSelect={vi.fn()}
        onClose={vi.fn()}
        emptyNav={<div>Nothing found</div>}
      >
        <div />
      </SettingsShell>,
    );

    expect(html).toContain('Nothing found');
  });
});
