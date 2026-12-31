// Whether a tapped session still exists, asked before the app leaves its server.

import { ApiError } from '../api/errors';
import { borrowApiClient } from '../api/transportFor';
import type { ServerConfig } from '../store/servers';

const CHECK_MS = 5_000;

/** True only when the daemon says so: an unreachable one is not an answer. */
export async function sessionIsGone(server: ServerConfig, sessionId: string): Promise<boolean> {
  const { api, release } = borrowApiClient(server);
  let timer: ReturnType<typeof setTimeout> | undefined;
  try {
    const late = new Promise<void>((resolve) => {
      timer = setTimeout(resolve, CHECK_MS);
    });
    await Promise.race([api.getSession(sessionId), late]);
    return false;
  } catch (error) {
    return error instanceof ApiError && error.status === 404;
  } finally {
    clearTimeout(timer);
    release();
  }
}
