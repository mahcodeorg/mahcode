// Display URLs for images shown in the transcript: uploaded attachments
// (seeded with the local `data:` URL when a message is sent, otherwise
// downloaded once from the daemon) and agent-produced image files.

/** Server answers that will not change on retry. */
function isPermanentImageError(error: unknown): boolean {
  const status = (error as { status?: unknown } | null)?.status;
  return status === 400 || status === 404 || status === 413;
}

export type AttachmentFetcher = (sessionId: string, name: string) => Promise<Blob>;
/** Downloads an image file the session referenced (by absolute path). */
export type SessionImageFetcher = (sessionId: string, path: string) => Promise<Blob>;

const cache = new Map<string, Promise<string>>();
/** Settled results, so remounted previews render synchronously. */
const settled = new Map<string, string | null>();

const keyOf = (sessionId: string, name: string) => `${sessionId}/${name}`;
const imageKey = (sessionId: string, path: string) => `img:${sessionId}:${path}`;

/** Remembers the local preview of a just-uploaded attachment. */
export function seedAttachmentUrl(sessionId: string, name: string, url: string): void {
  cache.set(keyOf(sessionId, name), Promise.resolve(url));
}

function cachedBlobUrl(key: string, load: () => Promise<Blob>, rememberFailure: (error: unknown) => boolean): Promise<string> {
  const hit = cache.get(key);
  if (hit) return hit;
  const pending = load().then((blob) => URL.createObjectURL(blob));
  cache.set(key, pending);
  pending.then(
    (url) => settled.set(key, url),
    (error: unknown) => {
      if (rememberFailure(error)) settled.set(key, null);
      else cache.delete(key);
    },
  );
  return pending;
}

/** Display URL for a stored attachment; failed loads are retried on the next call. */
export function attachmentUrl(fetcher: AttachmentFetcher, sessionId: string, name: string): Promise<string> {
  return cachedBlobUrl(keyOf(sessionId, name), () => fetcher(sessionId, name), () => false);
}

/**
 * Display URL for an image file referenced by a session. Permanent refusals
 * (400/404/413: not an image, not referenced, gone, too large) are remembered
 * so the preview stays hidden; network errors and 5xx retry on the next mount.
 */
export function sessionImageUrl(fetcher: SessionImageFetcher, sessionId: string, path: string): Promise<string> {
  return cachedBlobUrl(imageKey(sessionId, path), () => fetcher(sessionId, path), isPermanentImageError);
}

/** Already-settled result: a URL, `null` for a failed load, `undefined` when unknown. */
export function peekSessionImageUrl(sessionId: string, path: string): string | null | undefined {
  return settled.get(imageKey(sessionId, path));
}

/** Test hook. */
export function clearAttachmentCache(): void {
  cache.clear();
  settled.clear();
}
