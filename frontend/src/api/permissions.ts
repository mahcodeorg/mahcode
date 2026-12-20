// TypeScript contract for §4.3 Permission modes.
// Pure types, labels, constants, and route path builders (no fetch code).

import type { Uuid } from './types';

export type PermissionMode = 'ask' | 'accept-edits' | 'full-access';

export const DEFAULT_PERMISSION_MODE: PermissionMode = 'full-access';

export const PERMISSION_MODE_LABELS: Record<PermissionMode, string> = {
  ask: 'Ask for approval',
  'accept-edits': 'Accept edits',
  'full-access': 'Full access',
};

/**
 * Permission fields returned on `GET /api/sessions/{id}` (and `SessionRecord`
 * once E3 wires it).
 */
export interface SessionPermissionInfo {
  /**
   * Stored session override (`sessions.permission_mode`).
   * `null` means inherit the app setting `default_permission_mode` (currently `'full-access'`).
   */
  permission_mode: PermissionMode | null;
  /** Resolved mode that will take effect on the next turn. */
  effective_permission_mode: PermissionMode;
  /** Modes supported by this session's engine (drives the picker). */
  permission_modes: PermissionMode[];
}

/** `PATCH /api/sessions/{id}` permission payload (`null` resets to inherit). */
export interface UpdateSessionPermissionRequest {
  permission_mode: PermissionMode | null;
}

/**
 * Permission-mode changes reuse the existing `session_metadata_changed`
 * (`SystemEvent` in `frontend/src/api/types.ts`) broadcast; do not add a
 * separate event type here or modify `types.ts` in E0b.
 */
export const SESSION_PERMISSION_CHANGED_EVENT = 'session_metadata_changed' as const;

export const permissionRoutes = {
  session: (sessionId: Uuid): string => `/api/sessions/${encodeURIComponent(sessionId)}`,
} as const;
