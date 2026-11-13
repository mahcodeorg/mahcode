// Error helpers for the Automations API.

import { ApiError } from '../../api/errors';

export const UPDATE_DAEMON_MESSAGE = 'Update the daemon to use automations';

/**
 * A daemon without the feature answers `/api/automations` with 404 (no route)
 * or 405 (path matched a different method set). Only meaningful for the
 * collection endpoints (list / preview), where 404 cannot mean "not found".
 */
export function isAutomationsUnsupported(error: unknown): boolean {
  return error instanceof ApiError && (error.status === 404 || error.status === 405);
}

/** User-facing message for a failed automation request. */
export function automationErrorMessage(error: unknown): string {
  if (error instanceof ApiError) {
    if (error.detail) return error.detail;
    if (error.status === 404) return 'This automation no longer exists';
    return error.message;
  }
  return error instanceof Error ? error.message : String(error);
}
