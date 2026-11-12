// Where a bearer token may be sent. The token grants remote code execution on
// the daemon, so it only travels over HTTPS (or WSS) or to the loopback host.

export const TOKEN_TRANSPORT_MESSAGE = 'Tokens are only sent over HTTPS or to localhost.';

const LOOPBACK_HOSTS = new Set(['localhost', '127.0.0.1', '[::1]', '::1']);

export function isLoopbackHost(hostname: string): boolean {
  return LOOPBACK_HOSTS.has(hostname.toLowerCase());
}

/** True when `baseUrl` is a transport a token may be sent over. */
export function canSendToken(baseUrl: string): boolean {
  let url: URL;
  try {
    url = new URL(baseUrl);
  } catch {
    return false;
  }
  if (url.protocol === 'https:' || url.protocol === 'wss:') return true;
  if (url.protocol === 'http:' || url.protocol === 'ws:') return isLoopbackHost(url.hostname);
  return false;
}
