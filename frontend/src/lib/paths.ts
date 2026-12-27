// Paths that live on the server. The page can run on a phone or a Mac while the
// server is Windows, so what counts as a path follows the server's system, and
// a path already stored is read by its own shape.

import type { ApiClient } from '../api/http';

/** `C:\…`, `C:/…` or `\\server\share…`. */
const WINDOWS_ABSOLUTE = /^(?:[A-Za-z]:[\\/]|\\\\[^\\/])/;

/** Without surrounding space and one pair of quotes ("Copy as path"). */
export function unquotePath(raw: string): string {
  const text = raw.trim();
  const quote = text[0];
  return text.length > 1 && (quote === '"' || quote === "'") && text.endsWith(quote) ? text.slice(1, -1).trim() : text;
}

/** Whether `path` is a full path on a server running `os` (null: not known). */
export function isAbsoluteServerPath(path: string, os: string | null): boolean {
  if (os === 'windows') return WINDOWS_ABSOLUTE.test(path);
  if (os) return path.startsWith('/');
  return path.startsWith('/') || WINDOWS_ABSOLUTE.test(path);
}

/** A backslash is a legal file name character on Linux and macOS. */
function isWindowsPath(path: string): boolean {
  return WINDOWS_ABSOLUTE.test(path) || (path.includes('\\') && !path.includes('/'));
}

export function pathSeparator(path: string): '/' | '\\' {
  return isWindowsPath(path) && path.includes('\\') ? '\\' : '/';
}

export function pathSegments(path: string): string[] {
  return path.split(isWindowsPath(path) ? /[\\/]/ : '/').filter(Boolean);
}

/** The last segment, or the path itself for a root. */
export function baseName(path: string): string {
  return pathSegments(path).pop() ?? path;
}

/** An example folder that fits the server's system: `code/app` under a home. */
export function exampleFolder(os: string | null, ...segments: string[]): string {
  if (os === 'windows') return ['C:', 'Users', 'me', ...segments].join('\\');
  return ['', os === 'macos' ? 'Users' : 'home', 'me', ...segments].join('/');
}

/** The server's system, or null from a daemon that does not say. */
export async function serverOs(api: Pick<ApiClient, 'health'>): Promise<string | null> {
  try {
    return (await api.health()).os ?? null;
  } catch {
    return null;
  }
}
