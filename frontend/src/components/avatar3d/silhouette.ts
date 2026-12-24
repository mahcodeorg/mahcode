/**
 * The outline of what was drawn, as a CSS `clip-path`, so only the character
 * catches the pointer and the empty part of its box lets clicks through.
 */

/**
 * `alpha(x, y)` with y = 0 at the top. Each sampled row keeps its leftmost and
 * rightmost drawn pixel. Returns null when nothing was drawn.
 */
export function silhouetteClip(
  width: number,
  height: number,
  alpha: (x: number, y: number) => number,
  rows = 28,
  grow = 3,
): string | null {
  const left: string[] = [];
  const right: string[] = [];
  const percent = (value: number, of: number) => `${Math.round((Math.min(Math.max(value, 0), of) / of) * 1000) / 10}%`;
  const band = height / rows;
  const step = Math.max(1, Math.floor(width / 90));
  for (let row = 0; row < rows; row += 1) {
    let min = width;
    let max = -1;
    for (let sub = 0; sub < 3; sub += 1) {
      const y = Math.min(height - 1, Math.floor((row + (sub + 0.5) / 3) * band));
      for (let x = 0; x < width; x += step) {
        if (alpha(x, y) < 24) continue;
        if (x < min) min = x;
        if (x > max) max = x;
      }
    }
    if (max < 0) continue;
    for (const y of [row * band, (row + 1) * band]) {
      left.push(`${percent(min - grow, width)} ${percent(y, height)}`);
      right.push(`${percent(max + step + grow, width)} ${percent(y, height)}`);
    }
  }
  if (left.length === 0) return null;
  return `polygon(${[...left, ...right.reverse()].join(', ')})`;
}
