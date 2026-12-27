// Finds image file paths an agent mentioned (tool output, assistant text) so
// the transcript can show them as thumbnails.

import { isAttachmentPath } from './attachments';

export const MAX_IMAGE_PREVIEWS = 8;

const EXT = String.raw`\.(?:png|jpe?g|gif|webp)`;
// `/…`, `C:\…`, `C:/…` or `\\server\…`. A drive letter stands alone, so the
// `h:/` of `path:/tmp/a.png` is not one.
const ROOT = String.raw`(?:/|(?<![A-Za-z])[A-Za-z]:[\\/]|\\\\(?=[A-Za-z0-9]))`;
// Quoted / backticked paths may contain spaces.
const QUOTED = new RegExp(String.raw`(["'\`])(?:file://)?(${ROOT}[^"'\`\n]*?${EXT})\1`, 'gi');
// Unquoted paths stop at whitespace and common delimiters.
const BARE = new RegExp(String.raw`(?:file://)?(${ROOT}[^\s"'\`()<>\[\]{}]*?${EXT})(?![A-Za-z0-9_]|\.[A-Za-z0-9_])`, 'gi');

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

const IMAGE_EXT = /\.(?:png|jpe?g|gif|webp)$/i;

/**
 * Local absolute image path from a markdown image `src` (`/…`, `file:///…`,
 * `C:\…`, `C:/…`), or null. Query/hash suffixes are ignored for the extension
 * check and dropped from the result.
 */
export function localImagePath(src: string | null | undefined): string | null {
  if (!src) return null;
  let path = src.trim();
  if (/^file:\/\//i.test(path)) {
    path = path.slice(7);
    if (!path.startsWith('/')) return null;
    try {
      path = decodeURI(path);
    } catch {
      return null;
    }
    // file:///C:/x → C:/x
    if (/^\/[A-Za-z]:[\\/]/.test(path)) path = path.slice(1);
  }
  const isPosix = path.startsWith('/') && !path.startsWith('//');
  const isWindows = /^(?:[A-Za-z]:[\\/]|\\\\[^\\/])/.test(path);
  if (!isPosix && !isWindows) return null;
  path = path.replace(/[?#].*$/, '');
  return IMAGE_EXT.test(path) ? path : null;
}

const PREVIEW_TOOL = /screenshot|capture|image/i;
export const MAX_TOOL_PREVIEW_OUTPUT = 2000;

/**
 * The one image path worth previewing under a tool row: only image-producing
 * tools (name matches screenshot/capture/image) with short output. Shell,
 * read, grep, ls and friends never preview.
 */
export function toolPreviewPath(name: string, output: string | null | undefined): string | null {
  if (!output || output.length >= MAX_TOOL_PREVIEW_OUTPUT || !PREVIEW_TOOL.test(name)) return null;
  return findImagePaths(output)[0] ?? null;
}
