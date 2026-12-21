import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { contextView } from '../../../session/telemetry';
import { SessionInfoRows } from './SessionInfoRows';

describe('SessionInfoRows', () => {
  it('shows context, terminal and project/host rows', () => {
    const html = renderToStaticMarkup(
      <SessionInfoRows
        info={{
          view: contextView(50_000, 200_000, null),
          onOpenContext: () => {},
          terminal: { count: 2, open: false, onToggle: () => {} },
          projectPath: '/home/me/work/mahcode',
          serverName: 'Local',
          connection: 'open',
        }}
      />,
    );
    expect(html).toContain('Context');
    expect(html).toContain('25');
    expect(html).toContain('2 running');
    expect(html).toContain('mahcode');
    expect(html).toContain('Local');
  });

  it('hides the terminal row without a project', () => {
    const html = renderToStaticMarkup(
      <SessionInfoRows info={{ view: contextView(null, null, null), onOpenContext: () => {}, terminal: null }} />,
    );
    expect(html).not.toContain('Terminal');
    expect(html).toContain('not reported yet');
  });
});
