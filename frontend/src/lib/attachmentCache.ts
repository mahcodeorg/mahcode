// Display URLs for uploaded attachments: seeded with the local `data:` URL
// when a message is sent, otherwise downloaded once from the daemon.

export type AttachmentFetcher = (sessionId: string, name: string) => Promise<Blob>;

const cache = new Map<string, Promise<string>>();

const keyOf = (sessionId: string, name: string) => `${sessionId}/${name}`;

/** Remembers the local preview of a just-uploaded attachment. */
export function seedAttachmentUrl(sessionId: string, name: string, url: string): void {
  cache.set(keyOf(sessionId, name), Promise.resolve(url));
}

/** Display URL for a stored attachment; failed loads are retried on the next call. */
export function attachmentUrl(fetcher: AttachmentFetcher, sessionId: string, name: string): Promise<string> {
  const key = keyOf(sessionId, name);
  const hit = cache.get(key);
  if (hit) return hit;
  const pending = fetcher(sessionId, name).then((blob) => URL.createObjectURL(blob));
  cache.set(key, pending);
  pending.catch(() => cache.delete(key));
  return pending;
}

/** Test hook. */
export function clearAttachmentCache(): void {
  cache.clear();
}
