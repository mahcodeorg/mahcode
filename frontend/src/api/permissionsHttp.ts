// HTTP helper for updating a session's permission mode (§4.3).

import type { ApiClient } from './http';
import type { UpdateSessionPermissionRequest } from './permissions';
import type { SessionRecord, UpdateSessionRequest } from './types';

/**
 * Sends `PATCH /api/sessions/{id}` with `{ permission_mode }` (`null` resets to inherit).
 * Uses `ApiClient.updateSession` so auth, throttling, timeouts, and relay transport apply.
 */
export function updateSessionPermission(
  api: Pick<ApiClient, 'updateSession'>,
  sessionId: string,
  body: UpdateSessionPermissionRequest,
): Promise<SessionRecord> {
  return api.updateSession(sessionId, body as unknown as UpdateSessionRequest);
}
