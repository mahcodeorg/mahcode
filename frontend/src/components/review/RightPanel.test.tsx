import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import statusFixture from '../../test/fixtures/gitReview/status.json';
import diffFixture from '../../test/fixtures/gitReview/diff.json';
import prFixture from '../../test/fixtures/gitReview/pr.json';
import type { GitStatus } from '../../api/gitReview';
import { ChangesTab } from './ChangesTab';
import { CommitBox } from './CommitBox';
import { RightPanel } from './RightPanel';
import { canSubmitCommit, partitionStatusFiles, toFileDiffModels } from './changesModel';

describe('changesModel helpers', () => {
  it('partitions porcelain v2 status files into Staged and Unstaged groups', () => {
    const { staged, unstaged } = partitionStatusFiles(statusFixture.files);
    expect(staged).toEqual([
      { path: 'src/checkout/tax.ts', code: 'M', scope: 'staged', renamedFrom: undefined },
      {
        path: 'src/checkout/discount.ts',
        code: 'R',
        scope: 'staged',
        renamedFrom: 'src/checkout/promo.ts',
      },
    ]);
    expect(unstaged).toEqual([
      { path: 'src/checkout/tax.test.ts', code: '?', scope: 'unstaged' },
    ]);
  });

  it('places files with both index and worktree changes in both groups', () => {
    const { staged, unstaged } = partitionStatusFiles([
      { path: 'src/app.ts', x: 'M', y: 'M' },
    ]);
    expect(staged).toHaveLength(1);
    expect(unstaged).toHaveLength(1);
    expect(staged[0]?.scope).toBe('staged');
    expect(unstaged[0]?.scope).toBe('unstaged');
  });

  it('converts unified diff fixture to FileDiffModel for DiffView', () => {
    const models = toFileDiffModels(diffFixture.diff);
    expect(models).toHaveLength(1);
    expect(models[0]?.path).toBe('src/checkout/tax.ts');
    expect(models[0]?.stats).toEqual({ added: 2, removed: 1 });
  });

  it('gates commit submission on non-empty message, staged count > 0, and idle state', () => {
    expect(canSubmitCommit('', 1, false)).toBe(false);
    expect(canSubmitCommit('   \n', 2, false)).toBe(false);
    expect(canSubmitCommit('feat: x', 0, false)).toBe(false);
    expect(canSubmitCommit('feat: x', 1, true)).toBe(false);
    expect(canSubmitCommit('feat: x', 1, false)).toBe(true);
  });
});

describe('RightPanel & ChangesTab', () => {
  it('renders tab strip with Changes, Checks, Notes and optional close button', () => {
    const html = renderToStaticMarkup(
      <RightPanel
        workspaceId="ws-1"
        onClose={() => undefined}
        initialChangesSnapshot={{ status: statusFixture, pr: prFixture }}
      />,
    );
    expect(html).toContain('Changes');
    expect(html).toContain('Checks');
    expect(html).toContain('Notes');
    expect(html).toContain('aria-label="Close review panel"');
    expect(html).toContain('role="tab" aria-selected="true"');
  });

  it('renders Checks and Notes tabs when selected', () => {
    const checksHtml = renderToStaticMarkup(
      <RightPanel
        workspaceId="ws-1"
        initialTab="checks"
        initialChecksSnapshot={{ pr: null, checks: [] }}
      />,
    );
    expect(checksHtml).toContain('data-testid="checks-empty"');

    const notesHtml = renderToStaticMarkup(
      <RightPanel
        workspaceId="ws-1"
        initialTab="notes"
        initialNotesSnapshot={{ notes: [] }}
      />,
    );
    expect(notesHtml).toContain('data-testid="notes-empty"');
  });

  it('renders branch header, grouped Staged/Unstaged files, and PR link', () => {
    const html = renderToStaticMarkup(
      <ChangesTab
        workspaceId="ws-1"
        baseBranch="main"
        initialSnapshot={{ status: statusFixture, pr: prFixture }}
      />,
    );
    expect(html).toContain('feat/git-review');
    expect(html).toContain('→ main');
    expect(html).toContain('↑2');
    expect(html).toContain('Push');
    expect(html).toContain('PR #123');
    expect(html).toContain('Staged (2)');
    expect(html).toContain('Unstaged (1)');
    expect(html).toContain('src/checkout/promo.ts → src/checkout/discount.ts');
    expect(html).toContain('src/checkout/tax.test.ts');
  });

  it('renders Create PR button when no PR exists yet', () => {
    const html = renderToStaticMarkup(
      <ChangesTab
        workspaceId="ws-1"
        initialSnapshot={{ status: statusFixture, pr: null }}
      />,
    );
    expect(html).toContain('Create PR');
  });

  it('renders inline DiffView and truncated notice when a file is selected', () => {
    const html = renderToStaticMarkup(
      <ChangesTab
        workspaceId="ws-1"
        initialSnapshot={{
          status: statusFixture,
          selected: { path: 'src/checkout/tax.ts', scope: 'staged' },
          diff: { diff: diffFixture.diff, truncated: true },
        }}
      />,
    );
    expect(html).toContain('data-testid="inline-diff-panel"');
    expect(html).toContain('diff-view');
    expect(html).toContain('discounted');
    expect(html).toContain('data-testid="diff-truncated-notice"');
    expect(html).toContain('Diff truncated at 512 KiB.');
  });

  it('renders loading, empty, and error states', () => {
    const loadingHtml = renderToStaticMarkup(
      <ChangesTab workspaceId="ws-1" initialSnapshot={{ loading: true }} />,
    );
    expect(loadingHtml).toContain('Loading changes…');

    const emptyStatus: GitStatus = { branch: 'main', ahead: 0, behind: 0, files: [] };
    const emptyHtml = renderToStaticMarkup(
      <ChangesTab workspaceId="ws-1" initialSnapshot={{ status: emptyStatus }} />,
    );
    expect(emptyHtml).toContain('Working tree clean');

    const errorHtml = renderToStaticMarkup(
      <ChangesTab
        workspaceId="ws-1"
        initialSnapshot={{ loadError: 'Workspace not found.' }}
      />,
    );
    expect(errorHtml).toContain('Workspace not found.');
    expect(errorHtml).toContain('Retry');
  });

  it('disables Commit button when empty or nothing staged, and displays server errors', () => {
    const disabledHtml = renderToStaticMarkup(
      <CommitBox
        message=""
        stagedCount={0}
        onChange={() => undefined}
        onSubmit={() => undefined}
      />,
    );
    expect(disabledHtml).toContain('disabled=""');

    const errorHtml = renderToStaticMarkup(
      <CommitBox
        message="feat: update tax"
        stagedCount={1}
        error="Nothing staged to commit."
        onChange={() => undefined}
        onSubmit={() => undefined}
      />,
    );
    expect(errorHtml).toContain('data-testid="commit-error"');
    expect(errorHtml).toContain('Nothing staged to commit.');
  });
});
