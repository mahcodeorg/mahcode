import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';

const css = readFileSync(new URL('./index.css', import.meta.url), 'utf8');
const config = readFileSync(new URL('../tailwind.config.ts', import.meta.url), 'utf8');

/** Body of the first rule whose selector line starts with `selector`. */
function block(selector: string): string {
  const start = css.indexOf(selector);
  expect(start, `selector ${selector}`).toBeGreaterThanOrEqual(0);
  const open = css.indexOf('{', start);
  let depth = 0;
  for (let i = open; i < css.length; i++) {
    if (css[i] === '{') depth++;
    if (css[i] === '}' && --depth === 0) return css.slice(open + 1, i);
  }
  throw new Error('unbalanced css');
}

const defined = (body: string) => new Set([...body.matchAll(/^\s*--([\w-]+):/gm)].map((m) => m[1]));

const referenced = [
  ...[...config.matchAll(/token\('([\w-]+)'\)/g)].map((m) => m[1]),
  ...[...config.matchAll(/var\(--([\w-]+)\)/g)].map((m) => m[1]),
];

describe('theme tokens', () => {
  it('references tokens in tailwind.config.ts', () => {
    expect(referenced.length).toBeGreaterThan(25);
  });

  const light = defined(block(':root {'));
  const dark = defined(block(":root[data-theme='dark']"));
  const system = defined(block(":root:not([data-theme='light'])"));

  it.each(referenced)('light theme defines --%s', (name) => {
    expect(light.has(name)).toBe(true);
  });
  it.each(referenced)('dark theme resolves --%s', (name) => {
    // Dark inherits :root for tokens it does not override (e.g. same-percentage chat mixes).
    expect(dark.has(name) || light.has(name)).toBe(true);
  });
  it('explicit dark and system dark define the same overrides', () => {
    expect([...system].sort()).toEqual([...dark].sort());
  });
  it('dark overrides every base color triplet', () => {
    for (const name of ['bg', 'shell', 'surface', 'raised', 'border', 'fg', 'accent', 'accent-fg', 'working', 'danger', 'success']) {
      expect(dark.has(name), name).toBe(true);
    }
  });
});
