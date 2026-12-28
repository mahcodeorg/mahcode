import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vitest';
import checksFixture from '../../test/fixtures/gitReview/checks.json';
import diffFixture from '../../test/fixtures/gitReview/diff.json';
import notesFixture from '../../test/fixtures/gitReview/notes.json';
import prFixture from '../../test/fixtures/gitReview/pr.json';
import statusFixture from '../../test/fixtures/gitReview/status.json';
import type { PrCheck, PrInfo, ReviewNote } from '../../api/gitReview';
import type { WorkspaceHttpClient } from '../../api/workspacesHttp';
import { createLatestRequestGuard } from './asyncGuard';
import { ChangesTab } from './ChangesTab';
import { shouldRenderNoteAtTarget } from './ChangesDiffPanel';
import {
  ChecksTab,
  classifyCheckOutcome,
  formatCheckStatusLabel,
  formatFixChecksPrompt,
  loadChecksWithGuard,
} from './ChecksTab';
import { NotesTab, formatNoteLineRange, formatNotesForAgent, loadNotesWithGuard } from './NotesTab';
import { GitReviewError } from '../../api/gitReviewHttp';

const NOTES = notesFixture as ReviewNote[];

describe('ChecksTab', () => {
  it('classifies check outcomes and formats Fix with agent prompt', () => {
    expect(classifyCheckOutcome(checksFixture[0]!)).toBe('pass');
    expect(classifyCheckOutcome(checksFixture[1]!)).toBe('fail');
    expect(classifyCheckOutcome(checksFixture[2]!)).toBe('pending');

    const prompt = formatFixChecksPrompt(prFixture, [checksFixture[1]!]);
    expect(prompt).toContain('PR #123');
    expect(prompt).toContain('frontend vitest (FAILURE)');
  });

  it('formats check status labels as readable words instead of ALL CAPS', () => {
    expect(formatCheckStatusLabel({ state: 'COMPLETED', conclusion: 'SUCCESS' })).toBe('Passed');
    expect(formatCheckStatusLabel({ state: 'COMPLETED', conclusion: 'FAILURE' })).toBe('Failed');
    expect(formatCheckStatusLabel({ state: 'IN_PROGRESS', conclusion: null })).toBe('Running');
    expect(formatCheckStatusLabel({ state: 'COMPLETED', conclusion: 'SKIPPED' })).toBe('Skipped');
    expect(formatCheckStatusLabel({ state: 'COMPLETED', conclusion: 'CANCELLED' })).toBe('Cancelled');
    expect(formatCheckStatusLabel({ state: 'QUEUED', conclusion: null })).toBe('Queued');
    expect(formatCheckStatusLabel({ state: 'COMPLETED', conclusion: 'NEUTRAL' })).toBe('Neutral');
    expect(formatCheckStatusLabel({ state: 'COMPLETED', conclusion: 'TIMED_OUT' })).toBe('Timed out');
    expect(formatCheckStatusLabel({ state: 'COMPLETED', conclusion: 'ACTION_REQUIRED' })).toBe('Action required');
    expect(formatCheckStatusLabel({ state: 'CUSTOM_CHECK_STATE', conclusion: null })).toBe('Custom check state');
  });

  it('renders PR summary, check list, and Fix with agent button (enabled even without focused session)', () => {
    const html = renderToStaticMarkup(
      <ChecksTab
        workspaceId="ws-1"
        initialSnapshot={{ pr: prFixture, checks: checksFixture }}
      />,
    );
    expect(html).toContain('PR #123');
    expect(html).toContain('OPEN');
    expect(html).toContain('1 failing, 2 passing');
    expect(html).toContain('cargo test');
    expect(html).toContain('frontend vitest');
    expect(html).toContain('clippy');
    expect(html).toContain('Passed');
    expect(html).toContain('Failed');
    expect(html).toContain('Running');
    expect(html).not.toContain('SUCCESS');
    expect(html).not.toContain('FAILURE');
    expect(html).not.toContain('IN_PROGRESS');
    expect(html).toContain('Fix with agent');
    expect(html).not.toContain('disabled=""');

    const fixErrHtml = renderToStaticMarkup(
      <ChecksTab
        workspaceId="ws-1"
        initialSnapshot={{
          pr: prFixture,
          checks: checksFixture,
          fixError: 'Session not found.',
        }}
      />,
    );
    expect(fixErrHtml).toContain('data-testid="checks-fix-error"');
    expect(fixErrHtml).toContain('Session not found.');
    expect(fixErrHtml).toContain('Fix with agent');
  });

  it('renders empty state when no PR exists and 412 error state when gh is missing', () => {
    const emptyHtml = renderToStaticMarkup(
      <ChecksTab workspaceId="ws-1" initialSnapshot={{ pr: null, checks: [] }} />,
    );
    expect(emptyHtml).toContain('No pull request for this branch.');

    const errHtml = renderToStaticMarkup(
      <ChecksTab
        workspaceId="ws-1"
        initialSnapshot={{ error: 'GitHub CLI (gh) is not installed on the host.' }}
      />,
    );
    expect(errHtml).toContain('data-testid="checks-error"');
    expect(errHtml).toContain('GitHub CLI (gh) is not installed on the host.');
  });

  it('renders GitUnavailableState when opened directly on ChecksTab with git_not_installed or not_a_git_repo', async () => {
    const missingGitHtml = renderToStaticMarkup(
      <ChecksTab
        workspaceId="ws-1"
        initialSnapshot={{
          error: 'Git is not installed on this machine.',
          errorCode: 'git_not_installed',
        }}
      />,
    );
    expect(missingGitHtml).toContain('data-testid="git-not-installed-state"');
    expect(missingGitHtml).toContain('https://git-scm.com/downloads');
    expect(missingGitHtml).not.toContain('data-testid="checks-error"');

    const notRepoHtml = renderToStaticMarkup(
      <ChecksTab
        workspaceId="ws-1"
        initialSnapshot={{
          error: 'This folder is not a Git repository.',
          errorCode: 'not_a_git_repo',
        }}
      />,
    );
    expect(notRepoHtml).toContain('data-testid="not-a-git-repo-state"');
    expect(notRepoHtml).not.toContain('data-testid="checks-error"');

    const failingClient: WorkspaceHttpClient = {
      request: vi.fn(() =>
        Promise.reject(new GitReviewError('Git is not installed on this machine.', 412, 'git_not_installed')),
      ) as WorkspaceHttpClient['request'],
    };
    const guard = createLatestRequestGuard();
    let capturedCode: string | null = null;
    await loadChecksWithGuard(failingClient, 'ws-1', guard, {
      setLoading: vi.fn(),
      setError: vi.fn(),
      setErrorCode: (c) => {
        capturedCode = c;
      },
      setPr: vi.fn(),
      setChecks: vi.fn(),
    });
    expect(capturedCode).toBe('git_not_installed');
  });
});

describe('NotesTab', () => {
  it('formats note line ranges and agent prompt', () => {
    expect(formatNoteLineRange(NOTES[0]!)).toBe('40-44');
    expect(formatNoteLineRange(NOTES[1]!)).toBe('12');

    const formatted = formatNotesForAgent([NOTES[0]!]);
    expect(formatted).toContain('Review notes on the current changes:');
    expect(formatted).toContain('File: src/checkout/tax.ts');
    expect(formatted).toContain('Lines: 40-44');
    expect(formatted).toContain('VAT must be applied after the promo discount.');
  });

  it('renders notes list with delete buttons and Send N notes to agent (enabled even without focused session)', () => {
    const html = renderToStaticMarkup(
      <NotesTab
        workspaceId="ws-1"
        initialSnapshot={{ notes: NOTES }}
      />,
    );
    expect(html).toContain('2 notes');
    expect(html).toContain('src/checkout/tax.ts:40-44');
    expect(html).toContain('src/checkout/discount.ts:12');
    expect(html).toContain('Sent');
    expect(html).toContain('Delete note note-1');
    expect(html).toContain('Send 1 note to agent');
    expect(html).not.toMatch(/Send 1 note to agent<\/span><\/button>.*disabled/);
  });

  it('ignores stale NotesTab and ChecksTab loader responses (A slow, B fast -> B shown)', async () => {
    let resolveNotesA!: (v: ReviewNote[]) => void;
    let resolveNotesB!: (v: ReviewNote[]) => void;
    let notesCall = 0;
    const notesClient: WorkspaceHttpClient = {
      request: vi.fn(() => {
        notesCall += 1;
        return new Promise<ReviewNote[]>((r) => {
          if (notesCall === 1) resolveNotesA = r;
          else resolveNotesB = r;
        });
      }) as WorkspaceHttpClient['request'],
    };

    const notesGuard = createLatestRequestGuard();
    let appliedNotes: ReviewNote[] = [];
    const pNotesA = loadNotesWithGuard(notesClient, 'ws-1', notesGuard, {
      setLoading: vi.fn(),
      setError: vi.fn(),
      setNotes: (n) => {
        appliedNotes = n;
      },
    });
    const pNotesB = loadNotesWithGuard(notesClient, 'ws-1', notesGuard, {
      setLoading: vi.fn(),
      setError: vi.fn(),
      setNotes: (n) => {
        appliedNotes = n;
      },
    });

    resolveNotesB([NOTES[1]!]);
    await pNotesB;
    expect(appliedNotes.map((n) => n.id)).toEqual(['note-2']);

    resolveNotesA([NOTES[0]!]);
    await pNotesA;
    expect(appliedNotes.map((n) => n.id)).toEqual(['note-2']);

    let resolvePrA!: (v: PrInfo | null) => void;
    let resolvePrB!: (v: PrInfo | null) => void;
    let prCall = 0;
    const checksClient: WorkspaceHttpClient = {
      request: vi.fn((_m, path: string) => {
        if (path.endsWith('/pr')) {
          prCall += 1;
          return new Promise<PrInfo | null>((r) => {
            if (prCall === 1) resolvePrA = r;
            else resolvePrB = r;
          });
        }
        return Promise.resolve(checksFixture as PrCheck[]);
      }) as WorkspaceHttpClient['request'],
    };

    const checksGuard = createLatestRequestGuard();
    let appliedPr = null as PrInfo | null;
    const pChecksA = loadChecksWithGuard(checksClient, 'ws-1', checksGuard, {
      setLoading: vi.fn(),
      setError: vi.fn(),
      setPr: (p) => {
        appliedPr = p;
      },
      setChecks: vi.fn(),
    });
    const pChecksB = loadChecksWithGuard(checksClient, 'ws-1', checksGuard, {
      setLoading: vi.fn(),
      setError: vi.fn(),
      setPr: (p) => {
        appliedPr = p;
      },
      setChecks: vi.fn(),
    });

    const prB: PrInfo = { ...prFixture, number: 999 };
    resolvePrB(prB);
    await pChecksB;
    expect(appliedPr?.number).toBe(999);

    resolvePrA(prFixture);
    await pChecksA;
    expect(appliedPr?.number).toBe(999);
  });

  it('renders empty state when there are no notes', () => {
    const html = renderToStaticMarkup(
      <NotesTab workspaceId="ws-1" initialSnapshot={{ notes: [] }} />,
    );
    expect(html).toContain('data-testid="notes-empty"');
  });
});

describe('Diff gutter note popover & inline markers', () => {
  it('renders gutter + buttons, inline note markers, and Add note popover on diff lines', () => {
    const html = renderToStaticMarkup(
      <ChangesTab
        workspaceId="ws-1"
        initialSnapshot={{
          status: statusFixture,
          selected: { path: 'src/checkout/tax.ts', scope: 'unstaged' },
          diff: diffFixture,
          notes: [{ ...NOTES[0]!, line: 41, start_line: 40 }],
          noteDraft: { startLine: null, line: 40, body: 'Check rounding' },
        }}
      />,
    );
    expect(html).toContain('diff-gutter-add');
    expect(html).toContain('aria-label="Add note on line 40"');
    expect(html).toContain('data-testid="inline-note-note-1"');
    expect(html).toContain('VAT must be applied after the promo discount.');
    expect(html).toContain('data-testid="inline-note-popover"');
    expect(html).toContain('Add note for the agent');
    expect(html).toContain('Check rounding');
  });

  it('renders inline note markers and popovers only once on in-place edits sharing a line number', () => {
    expect(shouldRenderNoteAtTarget({ line: 10, kind: 'add', oldNo: null, newNo: 10 }, new Set([10]))).toBe(true);
    expect(shouldRenderNoteAtTarget({ line: 10, kind: 'del', oldNo: 10, newNo: null }, new Set([10]))).toBe(false);
    expect(shouldRenderNoteAtTarget({ line: 10, kind: 'del', oldNo: 10, newNo: null }, new Set([11]))).toBe(true);

    const inPlaceDiff = {
      ...diffFixture,
      diff: 'diff --git a/src/a.ts b/src/a.ts\nindex 1111111..2222222 100644\n--- a/src/a.ts\n+++ b/src/a.ts\n@@ -1,2 +1,2 @@\n-const a = 1;\n+const a = 2;\n export { a };\n',
    };
    const html = renderToStaticMarkup(
      <ChangesTab
        workspaceId="ws-1"
        initialSnapshot={{
          status: statusFixture,
          selected: { path: 'src/a.ts', scope: 'unstaged' },
          diff: inPlaceDiff,
          notes: [{ ...NOTES[0]!, id: 'note-inplace', path: 'src/a.ts', line: 1, start_line: null }],
          noteDraft: { startLine: null, line: 1, body: 'Draft on line 1' },
        }}
      />,
    );
    expect(html.split('data-testid="inline-note-note-inplace"').length - 1).toBe(1);
    expect(html.split('data-testid="inline-note-popover"').length - 1).toBe(1);
  });
});
