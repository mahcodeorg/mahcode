// Plain-text summaries of a bot's markdown instructions.

const BLOCK_MARKER = /^\s*(?:(?:[#>]+|[-*+](?=\s)|\d+[.)](?=\s))\s*)+/;

/** Drop the markdown markers of one line: block prefixes, emphasis, code ticks and link targets. */
function plainLine(line: string): string {
  if (/^\s*(?:```|~~~|(?:[-*_]\s*){3,}$)/.test(line)) return '';
  return line
    .replace(BLOCK_MARKER, '')
    .replace(/!?\[([^\]]*)\]\([^)]*\)/g, '$1')
    .replace(/(\*\*|__|`)/g, '')
    .replace(/\s+/g, ' ')
    .trim();
}

/** The instructions as one paragraph, capped at 130 characters; null when there is nothing to say. */
export function summarizeInstructions(raw: string | null | undefined): string | null {
  if (!raw) return null;
  const cleaned = raw.split('\n').map(plainLine).filter(Boolean).join(' ');
  if (!cleaned) return null;
  return cleaned.length > 130 ? `${cleaned.slice(0, 127).trimEnd()}…` : cleaned;
}

/** The first line that says something: body text is preferred over a heading. */
export function firstInstructionLine(raw: string | null | undefined): string | null {
  const lines = (raw ?? '').split('\n');
  const body = lines.filter((line) => !/^\s*#/.test(line)).map(plainLine).find(Boolean);
  return body ?? lines.map(plainLine).find(Boolean) ?? null;
}
