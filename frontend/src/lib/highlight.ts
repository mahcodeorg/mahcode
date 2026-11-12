// Per-line syntax highlighting for diff views using the bundled highlight.js.
// Highlighting runs over whole contiguous text so multi-line constructs
// (block comments, template strings) color correctly, then is split by line.

import hljs from 'highlight.js/lib/common';

export interface Segment {
  text: string;
  /** Space-separated hljs classes, or null for plain text. */
  cls: string | null;
}

const EXT_LANG: Record<string, string> = {
  rs: 'rust',
  ts: 'typescript',
  tsx: 'typescript',
  mts: 'typescript',
  cts: 'typescript',
  js: 'javascript',
  jsx: 'javascript',
  mjs: 'javascript',
  cjs: 'javascript',
  py: 'python',
  go: 'go',
  rb: 'ruby',
  java: 'java',
  kt: 'kotlin',
  kts: 'kotlin',
  swift: 'swift',
  c: 'c',
  h: 'c',
  cc: 'cpp',
  cpp: 'cpp',
  hpp: 'cpp',
  cs: 'csharp',
  php: 'php',
  sh: 'bash',
  bash: 'bash',
  zsh: 'bash',
  json: 'json',
  jsonc: 'json',
  yml: 'yaml',
  yaml: 'yaml',
  toml: 'ini',
  ini: 'ini',
  md: 'markdown',
  markdown: 'markdown',
  html: 'xml',
  htm: 'xml',
  xml: 'xml',
  svg: 'xml',
  vue: 'xml',
  css: 'css',
  scss: 'scss',
  less: 'less',
  sql: 'sql',
  lua: 'lua',
  pl: 'perl',
  r: 'r',
  diff: 'diff',
  patch: 'diff',
  mk: 'makefile',
  graphql: 'graphql',
  gql: 'graphql',
};

const NAME_LANG: Record<string, string> = {
  makefile: 'makefile',
  dockerfile: 'bash',
  'cargo.lock': 'ini',
};

/** highlight.js language for a file path, or null when unknown/unsupported. */
export function languageForPath(path: string | null | undefined): string | null {
  if (!path) return null;
  const base = path.split(/[\\/]/).pop()?.toLowerCase() ?? '';
  const byName = NAME_LANG[base];
  const ext = base.includes('.') ? base.slice(base.lastIndexOf('.') + 1) : '';
  const lang = byName ?? EXT_LANG[ext] ?? (ext || null);
  return lang && hljs.getLanguage(lang) ? lang : null;
}

const ENTITIES: Record<string, string> = { '&amp;': '&', '&lt;': '<', '&gt;': '>', '&quot;': '"', '&#x27;': "'", '&#39;': "'" };

function decode(text: string): string {
  return text.replace(/&(?:amp|lt|gt|quot|#x27|#39);/g, (m) => ENTITIES[m] ?? m);
}

/** Converts highlight.js HTML output into per-line segment lists. */
export function htmlToLines(html: string): Segment[][] {
  const lines: Segment[][] = [[]];
  const stack: string[] = [];
  const re = /<span class="([^"]*)">|<\/span>|([^<]+)/g;
  let m: RegExpExecArray | null;
  while ((m = re.exec(html)) !== null) {
    if (m[1] !== undefined) stack.push(m[1]);
    else if (m[2] !== undefined) {
      const cls = stack.length ? stack.join(' ') : null;
      decode(m[2])
        .split('\n')
        .forEach((part, i) => {
          if (i > 0) lines.push([]);
          if (part) lines[lines.length - 1]!.push({ text: part, cls });
        });
    } else stack.pop();
  }
  return lines;
}

const MAX_HIGHLIGHT_CHARS = 200_000;

/** Highlights `lines` as one block; falls back to plain segments when the language is unknown. */
export function highlightLines(lines: string[], lang: string | null): Segment[][] {
  const plain = () => lines.map((text) => (text ? [{ text, cls: null }] : []));
  const code = lines.join('\n');
  if (!lang || code.length > MAX_HIGHLIGHT_CHARS) return plain();
  try {
    const out = htmlToLines(hljs.highlight(code, { language: lang, ignoreIllegals: true }).value);
    return out.length === lines.length ? out : plain();
  } catch {
    return plain();
  }
}

/** Splits segments at character ranges, flagging segments inside a range as `marked`. */
export function markRanges(segments: Segment[], ranges: Array<[number, number]>): Array<Segment & { marked: boolean }> {
  if (ranges.length === 0) return segments.map((s) => ({ ...s, marked: false }));
  const out: Array<Segment & { marked: boolean }> = [];
  let pos = 0;
  for (const seg of segments) {
    const end = pos + seg.text.length;
    const cuts = new Set<number>([pos, end]);
    for (const [a, b] of ranges) {
      if (a > pos && a < end) cuts.add(a);
      if (b > pos && b < end) cuts.add(b);
    }
    const points = [...cuts].sort((x, y) => x - y);
    for (let i = 0; i < points.length - 1; i++) {
      const from = points[i]!;
      const to = points[i + 1]!;
      const marked = ranges.some(([a, b]) => from >= a && to <= b);
      out.push({ text: seg.text.slice(from - pos, to - pos), cls: seg.cls, marked });
    }
    pos = end;
  }
  return out;
}
