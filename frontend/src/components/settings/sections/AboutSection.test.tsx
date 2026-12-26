import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vitest';
import { UpdatesGroup } from './AboutSection';

const view = (available: string | null) =>
  renderToStaticMarkup(
    <UpdatesGroup updates={{ enabled: true, current: '1.6.0', available, command: 'mahcode update' }} onToggle={vi.fn()} />,
  );

describe('UpdatesGroup', () => {
  it('names a newer release and the command to run', () => {
    const html = view('1.7.0');
    expect(html).toContain('mahcode 1.7.0 is available');
    expect(html).toContain('mahcode update');
  });

  it('says nothing about releases when up to date, keeping the setting', () => {
    const html = view(null);
    expect(html).not.toContain('is available');
    expect(html).not.toContain('mahcode update');
    expect(html).toContain('role="switch"');
  });
});
