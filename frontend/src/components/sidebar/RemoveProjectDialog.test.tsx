import type { ReactNode } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vitest';
import type { ProjectRecord } from '../../api/types';
import { RemoveProjectDialog, RemoveProjectProgress } from './RemoveProjectDialog';

vi.mock('../ui/Sheet', () => ({
  Sheet: ({
    title,
    children,
    footer,
  }: {
    title: string;
    children: ReactNode;
    footer?: ReactNode;
  }) => (
    <div role="dialog" aria-modal="true" aria-label={title}>
      {children}
      {footer}
    </div>
  ),
}));

const PROJECT: ProjectRecord = {
  id: 'proj-1',
  name: 'mahcode',
  path: '/repo/mahcode',
  created_at: '2026-01-01T00:00:00Z',
};

describe('RemoveProjectDialog', () => {
  it('renders idle confirmation copy and action buttons without a progress bar', () => {
    const html = renderToStaticMarkup(
      <RemoveProjectDialog
        project={PROJECT}
        stats={{ sessions: 4, running: 0 }}
        onCancel={() => {}}
        onConfirm={async () => true}
      />,
    );
    expect(html).toContain('role="dialog"');
    expect(html).toContain('4 sessions');
    expect(html).toContain('Cancel');
    expect(html).toContain('Remove project');
    expect(html).not.toContain('role="progressbar"');
  });

  it('warns when running sessions block removal in idle state', () => {
    const html = renderToStaticMarkup(
      <RemoveProjectDialog
        project={PROJECT}
        stats={{ sessions: 2, running: 1 }}
        onCancel={() => {}}
        onConfirm={async () => false}
      />,
    );
    expect(html).toContain('A session is still running');
  });
});

describe('RemoveProjectProgress', () => {
  it('shows a pulsing determinate bar before the first session is deleted', () => {
    const html = renderToStaticMarkup(
      <RemoveProjectProgress initialSessions={5} currentSessions={5} />,
    );
    expect(html).toContain('role="progressbar"');
    expect(html).toContain('aria-valuemin="0"');
    expect(html).toContain('aria-valuemax="5"');
    expect(html).toContain('aria-valuenow="0"');
    expect(html).toContain('Removing sessions (0 / 5)…');
    expect(html).toContain('0%');
    expect(html).toContain('animate-pulse');
  });

  it('tracks live decrements as sessions are deleted', () => {
    const html = renderToStaticMarkup(
      <RemoveProjectProgress initialSessions={5} currentSessions={2} />,
    );
    expect(html).toContain('role="progressbar"');
    expect(html).toContain('aria-valuemin="0"');
    expect(html).toContain('aria-valuemax="5"');
    expect(html).toContain('aria-valuenow="3"');
    expect(html).toContain('Removing sessions (3 / 5)…');
    expect(html).toContain('60%');
    expect(html).toContain('width:60%');
    expect(html).not.toContain('animate-pulse');
  });

  it('shows finishing state once all initial sessions are removed', () => {
    const html = renderToStaticMarkup(
      <RemoveProjectProgress initialSessions={5} currentSessions={0} />,
    );
    expect(html).toContain('aria-valuenow="5"');
    expect(html).toContain('Finishing project cleanup…');
    expect(html).toContain('100%');
    expect(html).toContain('width:100%');
  });

  it('shows an indeterminate animated bar when the project has no sessions', () => {
    const html = renderToStaticMarkup(
      <RemoveProjectProgress initialSessions={0} currentSessions={0} />,
    );
    expect(html).toContain('role="progressbar"');
    expect(html).toContain('Removing project…');
    expect(html).toContain('animate-pulse');
    expect(html).not.toContain('aria-valuemax');
  });
});
