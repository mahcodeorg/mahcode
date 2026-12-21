import { describe, expect, it, vi } from 'vitest';
import { ApiError } from '../api/errors';
import type { UiStateDocument } from '../api/uiState';
import { isUnsupportedError, writeUiStatePatch } from './uiStateWrite';

const doc = (revision: number) => ({ revision }) as unknown as UiStateDocument;
const patch = { active_workspace_id: 'w1' } as never;

describe('writeUiStatePatch', () => {
  it('re-applies the patch on the server current revision after a 409', async () => {
    const put = vi.fn()
      .mockRejectedValueOnce(new ApiError('409', 409, 'revision_conflict'))
      .mockResolvedValueOnce(doc(8));
    const get = vi.fn().mockResolvedValue(doc(7));
    await expect(writeUiStatePatch({ put, get }, 3, patch)).resolves.toEqual(doc(8));
    expect(put).toHaveBeenNthCalledWith(1, 3, patch);
    expect(put).toHaveBeenNthCalledWith(2, 7, patch);
  });

  it('retries only once and rethrows other errors', async () => {
    const conflict = new ApiError('409', 409);
    const put = vi.fn().mockRejectedValue(conflict);
    await expect(writeUiStatePatch({ put, get: async () => doc(2) }, 1, patch)).rejects.toBe(conflict);
    expect(put).toHaveBeenCalledTimes(2);
    const boom = new ApiError('500', 500);
    const put2 = vi.fn().mockRejectedValue(boom);
    await expect(writeUiStatePatch({ put: put2, get: async () => doc(2) }, 1, patch)).rejects.toBe(boom);
    expect(put2).toHaveBeenCalledTimes(1);
  });

  it('treats only 404/405 as unsupported', () => {
    expect(isUnsupportedError(new ApiError('x', 404))).toBe(true);
    expect(isUnsupportedError(new ApiError('x', 405))).toBe(true);
    expect(isUnsupportedError(new ApiError('x', 500))).toBe(false);
    expect(isUnsupportedError(new Error('net'))).toBe(false);
  });
});
