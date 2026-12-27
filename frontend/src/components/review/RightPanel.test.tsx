import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vitest';
import statusFixture from '../../test/fixtures/gitReview/status.json';
import diffFixture from '../../test/fixtures/gitReview/diff.json';
import prFixture from '../../test/fixtures/gitReview/pr.json';
import type { GitDiffResponse, GitStatus, PrInfo, ReviewNote } from '../../api/gitReview';
import type { WorkspaceHttpClient } from '../../api/workspacesHttp';
import { createLatestRequestGuard } from './asyncGuard';
import { callComponent } from '../../testutil/callComponent';
import { ChangesFileList, unstagePathsForEntry } from './ChangesFileList';
import { ChangesTab, loadChangesWithGuard, loadDiffWithGuard } from './ChangesTab';
import { CommitBox, commitShortcutHint } from './CommitBox';
import { RightPanel, nextReviewTabForKey } from './RightPanel';
import {
  canSubmitCommit,
  partitionStatusFiles,
  resolveSelectedAfterStatus,
  toFileDiffModels,
} from './changesModel';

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
    expect(html).toContain('role="tab"');
    expect(html).toContain('aria-selected="true"');
    expect(html).toContain('aria-controls=');
    expect(html).toContain('aria-labelledby=');
    expect(html).toContain('tabindex="0"');
    expect(html).toContain('tabindex="-1"');
  });

  it('switches review tabs via ArrowLeft, ArrowRight, Home, and End keys', () => {
    expect(nextReviewTabForKey('changes', 'ArrowRight')).toBe('checks');
    expect(nextReviewTabForKey('checks', 'ArrowRight')).toBe('notes');
    expect(nextReviewTabForKey('notes', 'ArrowRight')).toBe('changes');
    expect(nextReviewTabForKey('changes', 'ArrowLeft')).toBe('notes');
    expect(nextReviewTabForKey('notes', 'ArrowLeft')).toBe('checks');
    expect(nextReviewTabForKey('notes', 'Home')).toBe('changes');
    expect(nextReviewTabForKey('changes', 'End')).toBe('notes');
    expect(nextReviewTabForKey('changes', 'Enter')).toBeNull();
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
    expect(errorHtml).not.toContain('Detached HEAD');
    expect(errorHtml).not.toContain('data-testid="commit-box"');

    const detachedStatus: GitStatus = { branch: null, ahead: 0, behind: 0, files: [] };
    const detachedHtml = renderToStaticMarkup(
      <ChangesTab workspaceId="ws-1" initialSnapshot={{ status: detachedStatus }} />,
    );
    expect(detachedHtml).toContain('Detached HEAD');
  });

  it('renders friendly git_not_installed and not_a_git_repo states hiding unavailable controls', () => {
    const missingGitHtml = renderToStaticMarkup(
      <RightPanel
        workspaceId="ws-1"
        initialChangesSnapshot={{
          loadError: 'Git is not installed on this machine.',
          loadErrorCode: 'git_not_installed',
        }}
      />,
    );
    expect(missingGitHtml).toContain('data-testid="git-not-installed-state"');
    expect(missingGitHtml).toContain('Git is not installed');
    expect(missingGitHtml).toContain('https://git-scm.com/downloads');
    expect(missingGitHtml).toContain('target="_blank"');
    expect(missingGitHtml).toContain('rel="noopener noreferrer"');
    expect(missingGitHtml).toContain('Check again');
    expect(missingGitHtml).not.toContain('Detached HEAD');
    expect(missingGitHtml).not.toContain('Push');
    expect(missingGitHtml).not.toContain('Create PR');
    expect(missingGitHtml).not.toContain('data-testid="commit-box"');

    const notRepoHtml = renderToStaticMarkup(
      <RightPanel
        workspaceId="ws-1"
        initialChangesSnapshot={{
          loadError: 'This folder is not a Git repository.',
          loadErrorCode: 'not_a_git_repo',
        }}
      />,
    );
    expect(notRepoHtml).toContain('data-testid="not-a-git-repo-state"');
    expect(notRepoHtml).toContain('Not a Git repository');
    expect(notRepoHtml).toContain('Check again');
    expect(notRepoHtml).not.toContain('https://git-scm.com/downloads');
    expect(notRepoHtml).not.toContain('Detached HEAD');
    expect(notRepoHtml).not.toContain('Push');
    expect(notRepoHtml).not.toContain('Create PR');
    expect(notRepoHtml).not.toContain('data-testid="commit-box"');

    const checksUnavailableHtml = renderToStaticMarkup(
      <RightPanel
        workspaceId="ws-1"
        initialTab="checks"
        initialChangesSnapshot={{ loadErrorCode: 'git_not_installed' }}
        initialChecksSnapshot={{ pr: null, checks: [] }}
      />,
    );
    expect(checksUnavailableHtml).toContain('data-testid="git-not-installed-state"');
    expect(checksUnavailableHtml).toContain('https://git-scm.com/downloads');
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
    expect(disabledHtml).toContain('Stage changes to commit');
    expect(disabledHtml).not.toContain('<textarea');

    const activeHtml = renderToStaticMarkup(
      <CommitBox
        message=""
        stagedCount={1}
        isMac
        onChange={() => undefined}
        onSubmit={() => undefined}
        onDraft={() => undefined}
      />,
    );
    expect(activeHtml).toContain('<textarea');
    expect(activeHtml).toContain('Draft message');
    expect(activeHtml).toContain('⌘Enter to commit');

    const nonMacHtml = renderToStaticMarkup(
      <CommitBox
        message=""
        stagedCount={1}
        isMac={false}
        onChange={() => undefined}
        onSubmit={() => undefined}
      />,
    );
    expect(nonMacHtml).toContain('Ctrl+Enter to commit');
    expect(nonMacHtml).not.toContain('⌘Enter');
    expect(commitShortcutHint(true)).toBe('⌘Enter');
    expect(commitShortcutHint(false)).toBe('Ctrl+Enter');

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

    const draftingHtml = renderToStaticMarkup(
      <CommitBox
        message="feat: wip"
        stagedCount={1}
        drafting
        onChange={() => undefined}
        onSubmit={() => undefined}
      />,
    );
    expect(draftingHtml).toMatch(/<textarea[^>]*disabled=""/);
  });

  it('unstages both path and renamedFrom for staged renames (single and Unstage all)', () => {
    const { staged, unstaged } = partitionStatusFiles(statusFixture.files);
    const renameEntry = staged.find((e) => e.path === 'src/checkout/discount.ts')!;
    expect(unstagePathsForEntry(renameEntry)).toEqual([
      'src/checkout/discount.ts',
      'src/checkout/promo.ts',
    ]);

    const onUnstage = vi.fn();
    const tree = callComponent(ChangesFileList, {
      staged,
      unstaged,
      selected: null,
      onSelect: () => undefined,
      onStage: () => undefined,
      onUnstage,
      onDiscard: () => undefined,
    });

    type ReactEl = { type?: unknown; props?: Record<string, unknown> };
    const collectSections = (node: unknown, acc: ReactEl[] = []): ReactEl[] => {
      if (Array.isArray(node)) {
        for (const item of node) collectSections(item, acc);
      } else if (node && typeof node === 'object' && 'type' in node && 'props' in node) {
        const el = node as ReactEl;
        if (el.props?.bulkLabel === 'Unstage all') acc.push(el);
        collectSections(el.props?.children, acc);
      }
      return acc;
    };

    const sections = collectSections(tree);
    expect(sections).toHaveLength(1);
    (sections[0]!.props!.onBulkAction as () => void)();
    expect(onUnstage).toHaveBeenCalledWith([
      'src/checkout/tax.ts',
      'src/checkout/discount.ts',
      'src/checkout/promo.ts',
    ]);
  });

  it('updates selected scope after stage/unstage and clears selection on discard', () => {
    expect(
      resolveSelectedAfterStatus(
        { path: 'src/a.ts', scope: 'unstaged' },
        [{ path: 'src/a.ts', x: 'M', y: ' ' }],
      ),
    ).toEqual({ path: 'src/a.ts', scope: 'staged' });

    expect(
      resolveSelectedAfterStatus(
        { path: 'src/a.ts', scope: 'staged' },
        [{ path: 'src/a.ts', x: ' ', y: 'M' }],
      ),
    ).toEqual({ path: 'src/a.ts', scope: 'unstaged' });

    expect(
      resolveSelectedAfterStatus({ path: 'src/a.ts', scope: 'unstaged' }, []),
    ).toBeNull();
  });

  it('ignores stale loadDiff and refresh responses when a newer request resolves first', async () => {
    let resolveA!: (v: GitDiffResponse) => void;
    let resolveB!: (v: GitDiffResponse) => void;
    let callIdx = 0;
    const client: WorkspaceHttpClient = {
      request: vi.fn(() => {
        callIdx += 1;
        return new Promise<GitDiffResponse>((resolve) => {
          if (callIdx === 1) resolveA = resolve;
          else resolveB = resolve;
        });
      }) as WorkspaceHttpClient['request'],
    };

    const guard = createLatestRequestGuard();
    let appliedDiff: GitDiffResponse | null = null;
    const applyDiff = {
      setDiffLoading: vi.fn(),
      setDiffError: vi.fn(),
      setDiff: (d: GitDiffResponse | null) => {
        appliedDiff = d;
      },
    };

    const pA = loadDiffWithGuard(client, 'ws-1', { path: 'a.ts', scope: 'unstaged' }, guard, applyDiff);
    const pB = loadDiffWithGuard(client, 'ws-1', { path: 'b.ts', scope: 'unstaged' }, guard, applyDiff);

    resolveB({ diff: 'diff-B', truncated: false });
    await pB;
    expect(appliedDiff).toEqual({ diff: 'diff-B', truncated: false });

    resolveA({ diff: 'diff-A', truncated: false });
    await pA;
    expect(appliedDiff).toEqual({ diff: 'diff-B', truncated: false });

    let resolveStatusSlow!: (v: GitStatus) => void;
    const slowClient: WorkspaceHttpClient = {
      request: vi.fn((_m, path: string) => {
        if (path.endsWith('/git/status')) {
          return new Promise<GitStatus>((r) => {
            resolveStatusSlow = r;
          });
        }
        return Promise.resolve(path.endsWith('/pr') ? null : []);
      }) as WorkspaceHttpClient['request'],
    };
    const refreshGuard = createLatestRequestGuard();
    let appliedStatus: GitStatus | null = null;
    const pRefresh = loadChangesWithGuard(slowClient, 'ws-1', refreshGuard, {
      setLoading: vi.fn(),
      setLoadError: vi.fn(),
      setStatus: (s) => {
        appliedStatus = s;
      },
      setPr: (_p: PrInfo | null) => undefined,
      setNotes: (_n: ReviewNote[]) => undefined,
    });
    refreshGuard.unmount();
    resolveStatusSlow(statusFixture);
    await pRefresh;
    expect(appliedStatus).toBeNull();
  });
});
