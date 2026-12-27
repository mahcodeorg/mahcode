import { afterEach, describe, expect, it, vi } from 'vitest';
import statusFixture from '../test/fixtures/gitReview/status.json';
import diffFixture from '../test/fixtures/gitReview/diff.json';
import prFixture from '../test/fixtures/gitReview/pr.json';
import checksFixture from '../test/fixtures/gitReview/checks.json';
import notesFixture from '../test/fixtures/gitReview/notes.json';
import {
  GitReviewError,
  commitGit,
  createGitReviewFetchClient,
  createPr,
  createReviewNote,
  deleteReviewNote,
  discardGitPaths,
  draftCommitMessage,
  fixPrChecks,
  formatGitReviewError,
  getGitDiff,
  getGitStatus,
  getPrChecks,
  getPrInfo,
  listReviewNotes,
  pushGit,
  sendReviewNotes,
  stageGitPaths,
  unstageGitPaths,
  updateReviewNote,
} from './gitReviewHttp';

function jsonResponse(status: number, body: unknown): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { 'Content-Type': 'application/json' },
  });
}

describe('gitReviewHttp', () => {
  afterEach(() => {
    vi.restoreAllMocks();
  });

  it('calls the expected endpoints and returns typed fixture payloads', async () => {
    const fetchMock = vi.fn<typeof fetch>();
    const client = createGitReviewFetchClient({
      baseUrl: 'http://127.0.0.1:4040/',
      token: 'secret',
      fetchFn: fetchMock,
    });

    fetchMock.mockResolvedValueOnce(jsonResponse(200, statusFixture));
    const status = await getGitStatus(client, 'ws 1');
    expect(status.branch).toBe('feat/git-review');
    expect(fetchMock).toHaveBeenLastCalledWith(
      'http://127.0.0.1:4040/api/workspaces/ws%201/git/status',
      expect.objectContaining({
        method: 'GET',
        headers: expect.objectContaining({ Authorization: 'Bearer secret' }),
      }),
    );

    fetchMock.mockResolvedValueOnce(jsonResponse(200, diffFixture));
    const diff = await getGitDiff(client, 'ws-1', { path: 'src/checkout/tax.ts', scope: 'staged' });
    expect(diff.truncated).toBe(false);
    expect(fetchMock).toHaveBeenLastCalledWith(
      'http://127.0.0.1:4040/api/workspaces/ws-1/git/diff?path=src%2Fcheckout%2Ftax.ts&scope=staged',
      expect.objectContaining({ method: 'GET' }),
    );

    fetchMock.mockResolvedValueOnce(jsonResponse(200, statusFixture));
    await stageGitPaths(client, 'ws-1', { paths: ['src/checkout/tax.test.ts'] });
    expect(fetchMock).toHaveBeenLastCalledWith(
      'http://127.0.0.1:4040/api/workspaces/ws-1/git/stage',
      expect.objectContaining({
        method: 'POST',
        body: JSON.stringify({ paths: ['src/checkout/tax.test.ts'] }),
      }),
    );

    fetchMock.mockResolvedValueOnce(jsonResponse(200, statusFixture));
    await unstageGitPaths(client, 'ws-1', { paths: ['src/checkout/tax.ts'] });
    expect(fetchMock).toHaveBeenLastCalledWith(
      'http://127.0.0.1:4040/api/workspaces/ws-1/git/unstage',
      expect.objectContaining({ method: 'POST' }),
    );

    fetchMock.mockResolvedValueOnce(jsonResponse(200, statusFixture));
    await discardGitPaths(client, 'ws-1', { paths: ['src/checkout/tax.test.ts'] });
    expect(fetchMock).toHaveBeenLastCalledWith(
      'http://127.0.0.1:4040/api/workspaces/ws-1/git/discard',
      expect.objectContaining({ method: 'POST' }),
    );

    fetchMock.mockResolvedValueOnce(jsonResponse(200, { commit: 'abc1234', status: statusFixture }));
    const committed = await commitGit(client, 'ws-1', { message: 'feat: tax' });
    expect(committed.commit).toBe('abc1234');
    expect(fetchMock).toHaveBeenLastCalledWith(
      'http://127.0.0.1:4040/api/workspaces/ws-1/git/commit',
      expect.objectContaining({
        method: 'POST',
        body: JSON.stringify({ message: 'feat: tax' }),
      }),
    );

    fetchMock.mockResolvedValueOnce(jsonResponse(200, { message: 'feat: apply promo before tax' }));
    const drafted = await draftCommitMessage(client, 'ws-1');
    expect(drafted.message).toBe('feat: apply promo before tax');

    fetchMock.mockResolvedValueOnce(jsonResponse(200, statusFixture));
    await pushGit(client, 'ws-1', { set_upstream: true });
    expect(fetchMock).toHaveBeenLastCalledWith(
      'http://127.0.0.1:4040/api/workspaces/ws-1/git/push',
      expect.objectContaining({
        method: 'POST',
        body: JSON.stringify({ set_upstream: true }),
      }),
    );

    fetchMock.mockResolvedValueOnce(jsonResponse(200, prFixture));
    const pr = await getPrInfo(client, 'ws-1');
    expect(pr?.number).toBe(123);

    fetchMock.mockResolvedValueOnce(jsonResponse(200, prFixture));
    const createdPr = await createPr(client, 'ws-1', { draft: true });
    expect(createdPr.url).toBe('https://github.com/mahcodeorg/mahcode/pull/123');
    expect(fetchMock).toHaveBeenLastCalledWith(
      'http://127.0.0.1:4040/api/workspaces/ws-1/git/pr',
      expect.objectContaining({
        method: 'POST',
        body: JSON.stringify({ draft: true }),
      }),
    );

    fetchMock.mockResolvedValueOnce(jsonResponse(200, checksFixture));
    const checks = await getPrChecks(client, 'ws-1');
    expect(checks).toHaveLength(3);
    expect(fetchMock).toHaveBeenLastCalledWith(
      'http://127.0.0.1:4040/api/workspaces/ws-1/git/checks',
      expect.objectContaining({ method: 'GET' }),
    );

    fetchMock.mockResolvedValueOnce(jsonResponse(200, notesFixture));
    const notes = await listReviewNotes(client, 'ws-1');
    expect(notes).toHaveLength(2);
    expect(fetchMock).toHaveBeenLastCalledWith(
      'http://127.0.0.1:4040/api/workspaces/ws-1/notes',
      expect.objectContaining({ method: 'GET' }),
    );

    fetchMock.mockResolvedValueOnce(jsonResponse(200, notesFixture[0]));
    const createdNote = await createReviewNote(client, 'ws-1', {
      path: 'src/checkout/tax.ts',
      start_line: 40,
      line: 44,
      scope: 'unstaged',
      body: 'VAT must be applied after the promo discount.',
    });
    expect(createdNote.id).toBe('note-1');

    fetchMock.mockResolvedValueOnce(jsonResponse(200, notesFixture[0]));
    await updateReviewNote(client, 'note-1', { body: 'Updated' });
    expect(fetchMock).toHaveBeenLastCalledWith(
      'http://127.0.0.1:4040/api/notes/note-1',
      expect.objectContaining({
        method: 'PATCH',
        body: JSON.stringify({ body: 'Updated' }),
      }),
    );

    fetchMock.mockResolvedValueOnce(jsonResponse(200, { deleted: true }));
    const deleted = await deleteReviewNote(client, 'note-1');
    expect(deleted.deleted).toBe(true);
    expect(fetchMock).toHaveBeenLastCalledWith(
      'http://127.0.0.1:4040/api/notes/note-1',
      expect.objectContaining({ method: 'DELETE' }),
    );

    fetchMock.mockResolvedValueOnce(jsonResponse(200, { session_id: 's-1', sent_count: 1 }));
    const sent = await sendReviewNotes(client, 'ws-1', { session_id: 's-1' });
    expect(sent).toEqual({ session_id: 's-1', sent_count: 1 });
    expect(fetchMock).toHaveBeenLastCalledWith(
      'http://127.0.0.1:4040/api/workspaces/ws-1/notes/send',
      expect.objectContaining({
        method: 'POST',
        body: JSON.stringify({ session_id: 's-1' }),
      }),
    );

    fetchMock.mockResolvedValueOnce(jsonResponse(200, { session_id: 's-new', sent_count: 2 }));
    const sentNew = await sendReviewNotes(client, 'ws-1', { new_session: {} });
    expect(sentNew).toEqual({ session_id: 's-new', sent_count: 2 });
    expect(fetchMock).toHaveBeenLastCalledWith(
      'http://127.0.0.1:4040/api/workspaces/ws-1/notes/send',
      expect.objectContaining({
        method: 'POST',
        body: JSON.stringify({ new_session: {} }),
      }),
    );

    fetchMock.mockResolvedValueOnce(jsonResponse(200, { session_id: 's-fix' }));
    const fixed = await fixPrChecks(client, 'ws-1', { session_id: 's-fix' });
    expect(fixed).toEqual({ session_id: 's-fix' });
    expect(fetchMock).toHaveBeenLastCalledWith(
      'http://127.0.0.1:4040/api/workspaces/ws-1/git/checks/fix',
      expect.objectContaining({
        method: 'POST',
        body: JSON.stringify({ session_id: 's-fix' }),
      }),
    );

    fetchMock.mockResolvedValueOnce(jsonResponse(200, { session_id: 's-fix-new' }));
    const fixedNew = await fixPrChecks(client, 'ws-1', {});
    expect(fixedNew).toEqual({ session_id: 's-fix-new' });
    expect(fetchMock).toHaveBeenLastCalledWith(
      'http://127.0.0.1:4040/api/workspaces/ws-1/git/checks/fix',
      expect.objectContaining({
        method: 'POST',
        body: JSON.stringify({}),
      }),
    );
  });

  it('maps §4.2 error codes (404/409/412/422/500) to readable GitReviewError messages', async () => {
    const cases: Array<{ status: number; code: string; detail?: string; expected: string }> = [
      { status: 404, code: 'workspace_not_found', expected: 'Workspace not found.' },
      { status: 409, code: 'nothing_staged', expected: 'Nothing staged to commit.' },
      {
        status: 412,
        code: 'git_not_installed',
        expected: 'Git is not installed on this machine.',
      },
      {
        status: 412,
        code: 'not_a_git_repo',
        expected: 'This folder is not a Git repository.',
      },
      { status: 412, code: 'gh_missing', expected: 'GitHub CLI (gh) is not installed on the host.' },
      {
        status: 412,
        code: 'gh_unauthenticated',
        expected: 'GitHub CLI (gh) is not authenticated on the host.',
      },
      {
        status: 422,
        code: 'invalid_path',
        detail: 'path escapes repo',
        expected: 'Invalid path: path escapes repo',
      },
      {
        status: 422,
        code: 'invalid_branch',
        detail: 'detached HEAD',
        expected: 'Invalid branch: detached HEAD',
      },
      { status: 422, code: 'invalid_message', expected: 'Commit message cannot be empty.' },
      { status: 422, code: 'invalid_note', detail: 'line must be >= 1', expected: 'Invalid note: line must be >= 1' },
      {
        status: 500,
        code: 'git_failed',
        detail: 'fatal: not a git repository',
        expected: 'Git failed: fatal: not a git repository',
      },
    ];

    for (const c of cases) {
      const fetchMock = vi.fn<typeof fetch>().mockResolvedValueOnce(
        jsonResponse(c.status, { error: c.code, message: c.detail }),
      );
      const client = createGitReviewFetchClient({ fetchFn: fetchMock });

      await expect(getGitStatus(client, 'ws-1')).rejects.toMatchObject({
        name: 'GitReviewError',
        status: c.status,
        code: c.code,
        message: c.expected,
      });
      expect(formatGitReviewError(c.status, c.code, c.detail)).toBe(c.expected);
    }

    const fetchFail = vi.fn<typeof fetch>().mockResolvedValueOnce(
      new Response('bad gateway', { status: 502 }),
    );
    const client = createGitReviewFetchClient({ fetchFn: fetchFail });
    await expect(getGitStatus(client, 'ws-1')).rejects.toBeInstanceOf(GitReviewError);
  });
});
