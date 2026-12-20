import { describe, expect, it } from 'vitest';
import type {
  GitDiffResponse,
  GitReviewErrorBody,
  GitStatus,
  PrCheck,
  PrInfo,
  ReviewNote,
  ReviewNoteScope,
} from './gitReview';
import { GIT_DIFF_MAX_BYTES, gitReviewRoutes } from './gitReview';
import type { PermissionMode, SessionPermissionInfo } from './permissions';
import {
  DEFAULT_PERMISSION_MODE,
  PERMISSION_MODE_LABELS,
  SESSION_PERMISSION_CHANGED_EVENT,
  permissionRoutes,
} from './permissions';
import type { FileMatch, FileMatchKind } from './files';
import { FILE_SEARCH_MAX_LIMIT, filesRoutes } from './files';

import statusFixture from '../test/fixtures/gitReview/status.json';
import diffFixture from '../test/fixtures/gitReview/diff.json';
import prFixture from '../test/fixtures/gitReview/pr.json';
import checksFixture from '../test/fixtures/gitReview/checks.json';
import notesFixture from '../test/fixtures/gitReview/notes.json';
import permissionSessionFixture from '../test/fixtures/permissions/session.json';
import filesSearchFixture from '../test/fixtures/files/search.json';

function asScope(value: string): ReviewNoteScope {
  expect(['unstaged', 'staged', 'branch']).toContain(value);
  return value as ReviewNoteScope;
}

function asPermissionMode(value: string): PermissionMode {
  expect(['ask', 'accept-edits', 'full-access']).toContain(value);
  return value as PermissionMode;
}

function asFileKind(value: string): FileMatchKind {
  expect(['file', 'dir']).toContain(value);
  return value as FileMatchKind;
}

describe('E0b API contract fixtures', () => {
  it('type-checks gitReview fixtures against contract types', () => {
    const status = statusFixture satisfies GitStatus;
    const diff = diffFixture satisfies GitDiffResponse;
    const pr = prFixture satisfies PrInfo;
    const checks = checksFixture satisfies PrCheck[];
    const notes = notesFixture.map((note) => ({
      ...note,
      scope: asScope(note.scope),
    })) satisfies ReviewNote[];
    const err = { error: 'gh_missing' } satisfies GitReviewErrorBody;

    expect(status.files.some((f) => f.x === 'R' && Boolean(f.renamed_from))).toBe(true);
    expect(status.files.some((f) => f.x === '?' && f.y === '?')).toBe(true);
    expect(diff.truncated).toBe(false);
    expect(pr.number).toBe(123);
    expect(checks.some((c) => c.conclusion === 'FAILURE')).toBe(true);
    expect(notes).toHaveLength(2);
    expect(err.error).toBe('gh_missing');
    expect(GIT_DIFF_MAX_BYTES).toBe(512 * 1024);
    expect(gitReviewRoutes.diff('ws 1', { path: 'a.ts', scope: 'unstaged' })).toBe(
      '/api/workspaces/ws%201/git/diff?path=a.ts&scope=unstaged',
    );
  });

  it('type-checks permissions fixture and labels', () => {
    const session = {
      permission_mode:
        permissionSessionFixture.permission_mode === null
          ? null
          : asPermissionMode(permissionSessionFixture.permission_mode),
      effective_permission_mode: asPermissionMode(permissionSessionFixture.effective_permission_mode),
      permission_modes: permissionSessionFixture.permission_modes.map(asPermissionMode),
    } satisfies SessionPermissionInfo;

    expect(session.permission_mode).toBeNull();
    expect(session.effective_permission_mode).toBe(DEFAULT_PERMISSION_MODE);
    expect(PERMISSION_MODE_LABELS[session.effective_permission_mode]).toBe('Full access');
    expect(SESSION_PERMISSION_CHANGED_EVENT).toBe('session_metadata_changed');
    expect(permissionRoutes.session('s-1')).toBe('/api/sessions/s-1');
  });

  it('type-checks files search fixture', () => {
    const matches = filesSearchFixture.map((entry) => ({
      ...entry,
      kind: asFileKind(entry.kind),
    })) satisfies FileMatch[];

    expect(matches.some((m) => m.kind === 'dir')).toBe(true);
    expect(matches.some((m) => m.kind === 'file')).toBe(true);
    expect(FILE_SEARCH_MAX_LIMIT).toBe(200);
    expect(filesRoutes.search('ws-1', { q: 'tax', limit: 50 })).toBe(
      '/api/workspaces/ws-1/files?q=tax&limit=50',
    );
  });
});
