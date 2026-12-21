// Stable per-project accent hue and initial for the sidebar's project avatars.

/** Number of curated avatar hues (see `.project-avatar[data-hue]` in index.css). */
export const PROJECT_HUE_COUNT = 8;

/** FNV-1a hash of the project id into one of the curated hues. */
export function projectHueIndex(key: string): number {
  let hash = 0x811c9dc5;
  for (let i = 0; i < key.length; i++) {
    hash ^= key.charCodeAt(i);
    hash = Math.imul(hash, 0x01000193) >>> 0;
  }
  return hash % PROJECT_HUE_COUNT;
}

/** First letter or digit of the project name, uppercased; `#` when none. */
export function projectInitial(label: string): string {
  const match = /[\p{L}\p{N}]/u.exec(label.trim());
  return match ? match[0].toUpperCase() : '#';
}
