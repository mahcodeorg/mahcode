const BACKTICK_FENCE_RE = /^ {0,3}(`{3,})[^`]*$/;
const TILDE_FENCE_RE = /^ {0,3}(~{3,})/;
const INDENTED_BACKTICK_FENCE_RE = /^[ \t]*(`{3,})[^`]*$/;
const INDENTED_TILDE_FENCE_RE = /^[ \t]*(~{3,})/;
const REF_DEF_RE = /^ {0,3}\[[^\]]+\]:/;
const THEMATIC_BREAK_RE = /^ {0,3}(?:(\*[ \t]*){3,}|(-[ \t]*){3,}|(_[ \t]*){3,})$/;
const UNORDERED_LIST_RE = /^([ \t]{0,3})([-*+])(?:[ \t]+|$)/;
const ORDERED_LIST_RE = /^([ \t]{0,3})(\d{1,9})([.)])(?:[ \t]+|$)/;
const INDENTED_RE = /^(?:[ \t]{2,}|\t)/;
const BLOCKQUOTE_RE = /^ {0,3}>/;

interface FenceState {
  char: '`' | '~';
  length: number;
}

interface LineSpan {
  /** Start offset in the original string. */
  start: number;
  /** End offset in the original string (excluding trailing `\r`/`\n`). */
  end: number;
  /** Line text without trailing `\r`/`\n`. */
  text: string;
}

function splitLines(input: string): LineSpan[] {
  const lines: LineSpan[] = [];
  let start = 0;
  while (start < input.length) {
    const nl = input.indexOf('\n', start);
    const rawEnd = nl === -1 ? input.length : nl;
    const end = rawEnd > start && input[rawEnd - 1] === '\r' ? rawEnd - 1 : rawEnd;
    lines.push({ start, end, text: input.slice(start, end) });
    if (nl === -1) break;
    start = nl + 1;
  }
  return lines;
}

function matchOpeningFence(line: string, allowIndent: boolean): FenceState | null {
  const bt = (allowIndent ? INDENTED_BACKTICK_FENCE_RE : BACKTICK_FENCE_RE).exec(line);
  if (bt?.[1]) return { char: '`', length: bt[1].length };
  const tl = (allowIndent ? INDENTED_TILDE_FENCE_RE : TILDE_FENCE_RE).exec(line);
  if (tl?.[1]) return { char: '~', length: tl[1].length };
  return null;
}

function isClosingFence(line: string, fence: FenceState, allowIndent: boolean): boolean {
  const stripped = allowIndent ? line.replace(/^[ \t]*/, '') : line.replace(/^ {0,3}/, '');
  let count = 0;
  while (count < stripped.length && stripped[count] === fence.char) count++;
  return count >= fence.length && /^[ \t]*$/.test(stripped.slice(count));
}

function isBlank(line: string): boolean {
  return /^[ \t]*$/.test(line);
}

function isListItem(line: string): boolean {
  if (THEMATIC_BREAK_RE.test(line)) return false;
  return UNORDERED_LIST_RE.test(line) || ORDERED_LIST_RE.test(line);
}

function isBlockquote(line: string): boolean {
  return BLOCKQUOTE_RE.test(line);
}

function hasReferenceDefinitions(lines: LineSpan[]): boolean {
  let fence: FenceState | null = null;
  for (const line of lines) {
    if (fence) {
      if (isClosingFence(line.text, fence, false)) fence = null;
      continue;
    }
    const open = matchOpeningFence(line.text, false);
    if (open) {
      fence = open;
      continue;
    }
    if (REF_DEF_RE.test(line.text)) return true;
  }
  return false;
}

function nextNonBlankIndex(lines: LineSpan[], from: number): number {
  for (let i = from; i < lines.length; i++) {
    const candidate = lines[i];
    if (candidate && !isBlank(candidate.text)) return i;
  }
  return -1;
}

/**
 * Split markdown text into independent top-level blocks so streaming updates
 * only re-parse and re-highlight the trailing unfinished block.
 *
 * When a document contains reference link or footnote definitions outside
 * fenced code blocks, the whole text is returned as a single block so all
 * references continue to resolve.
 */
export function splitMarkdownBlocks(text: string): string[] {
  if (!text || !text.trim()) return [];

  const lines = splitLines(text);
  if (hasReferenceDefinitions(lines)) return [text];

  const blocks: string[] = [];
  let blockStart = -1;
  let blockLastEnd = -1;
  let fence: FenceState | null = null;
  let fenceAllowIndent = false;
  let inList = false;
  let inBlockquote = false;

  const flush = () => {
    if (blockStart !== -1) {
      blocks.push(text.slice(blockStart, blockLastEnd));
      blockStart = -1;
      blockLastEnd = -1;
    }
    inList = false;
    inBlockquote = false;
  };

  for (let i = 0; i < lines.length; i++) {
    const line = lines[i];
    if (!line) continue;

    if (fence) {
      if (blockStart === -1) blockStart = line.start;
      blockLastEnd = line.end;
      if (isClosingFence(line.text, fence, fenceAllowIndent)) {
        fence = null;
        fenceAllowIndent = false;
      }
      continue;
    }

    if (isBlank(line.text)) {
      if (blockStart === -1) continue;

      const nextIdx = nextNonBlankIndex(lines, i + 1);
      if (nextIdx === -1) {
        flush();
        break;
      }

      const nextLine = lines[nextIdx]?.text ?? '';
      if (inList && (isListItem(nextLine) || INDENTED_RE.test(nextLine))) {
        i = nextIdx - 1;
        continue;
      }
      if (inBlockquote && isBlockquote(nextLine)) {
        i = nextIdx - 1;
        continue;
      }

      flush();
      i = nextIdx - 1;
      continue;
    }

    const opening = matchOpeningFence(line.text, inList);
    if (opening) {
      if (blockStart === -1) blockStart = line.start;
      blockLastEnd = line.end;
      fence = opening;
      fenceAllowIndent = inList;
      continue;
    }

    if (blockStart === -1) {
      blockStart = line.start;
      if (isListItem(line.text)) {
        inList = true;
      } else if (isBlockquote(line.text)) {
        inBlockquote = true;
      }
    } else if (!inList && !inBlockquote) {
      // A list or blockquote can start directly after a paragraph line without
      // a blank line in GFM; track it so subsequent blank-line lookaheads work.
      if (isListItem(line.text)) {
        inList = true;
      } else if (isBlockquote(line.text)) {
        inBlockquote = true;
      }
    }

    blockLastEnd = line.end;
  }

  flush();
  return blocks;
}
