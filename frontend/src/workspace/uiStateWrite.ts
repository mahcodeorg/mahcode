// One serialized UI-state write: on a 409 the dropped patch is re-applied onto
// the server's current document and retried once.

import { ApiError } from '../api/errors';
import type { UiStateDocument } from '../api/uiState';
import type { UiStatePatch } from './uiStatePatch';

export interface UiStateWriteDeps {
  put: (baseRevision: number, patch: UiStatePatch) => Promise<UiStateDocument>;
  get: () => Promise<UiStateDocument>;
}

export async function writeUiStatePatch(
  deps: UiStateWriteDeps,
  baseRevision: number,
  patch: UiStatePatch,
): Promise<UiStateDocument> {
  try {
    return await deps.put(baseRevision, patch);
  } catch (err) {
    if (!(err instanceof ApiError) || err.status !== 409) throw err;
    const current = await deps.get();
    return deps.put(current.revision, patch);
  }
}

/** Only a daemon without the endpoint disables syncing; other errors are transient. */
export function isUnsupportedError(err: unknown): boolean {
  return err instanceof ApiError && (err.status === 404 || err.status === 405);
}
