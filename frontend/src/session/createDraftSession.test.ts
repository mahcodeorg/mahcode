import { describe, expect, it, vi } from 'vitest';
import { ApiError } from '../api/errors';
import type { SessionRecord } from '../api/types';
import { createDraftSession, DraftPermissionModeError } from './createDraftSession';

const record = (over: Partial<SessionRecord> = {}) => ({ id: 's1', selected_model: null, ...over }) as unknown as SessionRecord;

function fakeApi(over: Record<string, unknown> = {}) {
  const request = vi.fn().mockResolvedValue({ session_id: 's1' });
  return {
    request,
    api: {
      workspaceClient: () => ({ request }),
      getSession: vi.fn().mockResolvedValue(record()),
      createSession: vi.fn().mockResolvedValue(record({ id: 's2' })),
      updateSession: vi.fn().mockImplementation(async (_id: string, body: object) => record(body as Partial<SessionRecord>)),
      ...over,
    } as never,
  };
}

describe('createDraftSession', () => {
  it('creates in the workspace with the chosen model and permission mode', async () => {
    const { api, request } = fakeApi();
    const out = await createDraftSession(api, { workspaceId: 'w1', projectId: 'p1' }, { model: 'm1', permissionMode: 'ask' });
    expect(request).toHaveBeenCalledWith('POST', '/api/workspaces/w1/sessions', { model: 'm1' });
    expect((api as { updateSession: ReturnType<typeof vi.fn> }).updateSession).toHaveBeenCalledWith('s1', { permission_mode: 'ask' });
    expect(out.id).toBe('s1');
  });
  it('rejects with the created session when the permission mode cannot be set', async () => {
    const { api } = fakeApi({ updateSession: vi.fn().mockRejectedValue(new Error('boom')) });
    const failure = await createDraftSession(api, { workspaceId: 'w1', projectId: 'p1' }, { model: null, permissionMode: 'ask' }).catch((e: unknown) => e);
    expect(failure).toBeInstanceOf(DraftPermissionModeError);
    expect(failure).toMatchObject({ record: { id: 's1' }, mode: 'ask', message: 'boom' });
  });
  it('words an unsupported permission mode like the app does', async () => {
    const refusal = new ApiError('daemon text', 422, 'unsupported_permission_mode');
    const { api } = fakeApi({ updateSession: vi.fn().mockRejectedValue(refusal) });
    const failure = await createDraftSession(api, { workspaceId: 'w1', projectId: 'p1' }, { model: null, permissionMode: 'ask' }).catch((e: unknown) => e);
    expect(failure).toBeInstanceOf(DraftPermissionModeError);
    expect(failure).toMatchObject({ message: 'this model does not support it. Pick another mode or model.', cause: refusal });
  });
  it('does not touch permissions when inheriting the default', async () => {
    const { api } = fakeApi({ getSession: vi.fn().mockResolvedValue(record({ selected_model: 'm1' })) });
    await createDraftSession(api, { workspaceId: 'w1', projectId: 'p1' }, { model: 'm1', permissionMode: null });
    expect((api as { updateSession: ReturnType<typeof vi.fn> }).updateSession).not.toHaveBeenCalled();
  });
  it('falls back to the project when there is no workspace', async () => {
    const { api, request } = fakeApi();
    const out = await createDraftSession(api, { workspaceId: null, projectId: 'p1' }, { model: null, permissionMode: null });
    expect(request).not.toHaveBeenCalled();
    expect(out.id).toBe('s2');
  });
  it('rejects an empty draft', async () => {
    const { api } = fakeApi();
    await expect(createDraftSession(api, { workspaceId: null, projectId: null }, { model: null, permissionMode: null })).rejects.toThrow();
  });
});
