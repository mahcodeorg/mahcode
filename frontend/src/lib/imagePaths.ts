// Finds image file paths an agent mentioned (tool output, assistant text) so
// the transcript can show them as thumbnails.

import { isAttachmentPath } from './attachments';

export const MAX_IMAGE_PREVIEWS = 8;

const EXT = String.raw`\.(?:png|jpe?g|gif|webp)`;
// Quoted / backticked paths may contain spaces.
const QUOTED = new RegExp(String.raw`(["'\`])(?:file://)?((?:/|[A-Za-z]:\\)[^"'\`\n]*?${EXT})\1`, 'gi');
// Unquoted paths stop at whitespace and common delimiters.
const BARE = new RegExp(String.raw`(?:file://)?((?:/|[A-Za-z]:\\)[^\s"'\`()<>\[\]{}]*?${EXT})(?![A-Za-z0-9_]|\.[A-Za-z0-9_])`, 'gi');

/** Text preceding `index` ends in a char that may legitimately precede a path. */
function boundaryBefore(text: string, index: number): boolean {
  if (index === 0) return true;
  return /[\s"'`(<[{=:,]/.test(text[index - 1]!);
}

/**
 * Absolute image paths (`/…` or `C:\…`, .png/.jpg/.jpeg/.gif/.webp) found in
 * `text`, deduped in order of appearance, capped at [`MAX_IMAGE_PREVIEWS`].
 * Uploaded attachment paths are excluded (they use the attachment route).
 */
export function findImagePaths(text: string): string[] {
  if (!text) return [];
  const hits: { index: number; path: string }[] = [];
  const covered: [number, number][] = [];
  for (const m of text.matchAll(QUOTED)) {
    hits.push({ index: m.index, path: m[2]! });
    covered.push([m.index, m.index + m[0].length]);
  }
  for (const m of text.matchAll(BARE)) {
    if (covered.some(([a, b]) => m.index >= a && m.index < b)) continue;
    if (!boundaryBefore(text, m.index)) continue;
    // A `/` inside a word (e.g. `foo/bar.png`, URLs) is not an absolute path.
    hits.push({ index: m.index, path: m[1]! });
  }
  hits.sort((a, b) => a.index - b.index);
  const out: string[] = [];
  for (const { path } of hits) {
    if (path.startsWith('//') || isAttachmentPath(path) || out.includes(path)) continue;
    out.push(path);
    if (out.length >= MAX_IMAGE_PREVIEWS) break;
  }
  return out;
}
