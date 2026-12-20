import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { NewWorkspaceDialog } from './NewWorkspaceDialog';

describe('NewWorkspaceDialog (§5.5)', () => {
  it('renders nothing when closed', () => {
    const html = renderToStaticMarkup(
      <NewWorkspaceDialog open={false} onSubmit={() => {}} onCancel={() => {}} />,
    );
    expect(html).toBe('');
  });

  it('renders accessible dialog with project selector and optional fields', () => {
    const html = renderToStaticMarkup(
      <NewWorkspaceDialog
        open
        projects={[
          { id: 'p1', name: 'mahcode' },
          { id: 'p2', name: 'docs' },
        ]}
        selectedProjectId="p1"
        onSubmit={() => {}}
        onCancel={() => {}}
      />,
    );
    expect(html).toContain('role="dialog"');
    expect(html).toContain('aria-modal="true"');
    expect(html).toContain('<select');
    expect(html).toContain('mahcode');
    expect(html).toContain('docs');
    expect(html).toContain('placeholder="Auto-generated slug"');
    expect(html).toContain('placeholder="mahcode/&lt;name&gt;"');
    expect(html).toContain('Base ref');
    expect(html).toContain('Note');
    expect(html).toContain('Cancel');
    expect(html).toContain('Create workspace');
  });

  it('renders a fixed project label when provided', () => {
    const html = renderToStaticMarkup(
      <NewWorkspaceDialog
        open
        fixedProjectLabel="mahcode"
        onSubmit={() => {}}
        onCancel={() => {}}
      />,
    );
    expect(html).not.toContain('<select');
    expect(html).toContain('mahcode');
  });

  it('renders inline error alert and pending spinner state', () => {
    const html = renderToStaticMarkup(
      <NewWorkspaceDialog
        open
        fixedProjectLabel="mahcode"
        pending
        error="Workspace name already taken"
        onSubmit={() => {}}
        onCancel={() => {}}
      />,
    );
    expect(html).toContain('role="alert"');
    expect(html).toContain('Workspace name already taken');
    expect(html).toContain('animate-spin');
    expect(html).toContain('disabled=""');
  });
});
