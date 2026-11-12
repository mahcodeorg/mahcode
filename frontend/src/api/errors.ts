// Errors shared by the HTTP client and the transports.

import { TOKEN_REJECTED_MESSAGE, getAuthState, throttledMessage } from '../store/authState';

export class ApiError extends Error {
  constructor(
    message: string,
    readonly status: number,
  ) {
    super(message);
    this.name = 'ApiError';
  }
}

/**
 * Error thrown locally, without a request, while the server's auth state
 * blocks traffic. `rejectedMessage` lets relay servers say "pair again".
 */
export function authBlockedError(key: string, now = Date.now(), rejectedMessage = TOKEN_REJECTED_MESSAGE): ApiError | null {
  const state = getAuthState(key, now);
  if (state.kind === 'token_rejected') return new ApiError(rejectedMessage, 401);
  if (state.kind === 'throttled') return new ApiError(throttledMessage(state.until, now), 429);
  return null;
}
