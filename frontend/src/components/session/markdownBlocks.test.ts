import { describe, expect, it } from 'vitest';
import { splitMarkdownBlocks } from './markdownBlocks';

describe('splitMarkdownBlocks', () => {
  it('returns an empty array for empty or whitespace-only input', () => {
    expect(splitMarkdownBlocks('')).toEqual([]);
    expect(splitMarkdownBlocks('   \n\t\n  ')).toEqual([]);
    expect(splitMarkdownBlocks('\r\n\r\n')).toEqual([]);
  });

  it('splits paragraphs separated by blank lines', () => {
    const md = 'First paragraph.\n\nSecond paragraph.\nline two.\n\n\nThird paragraph.';
    expect(splitMarkdownBlocks(md)).toEqual([
      'First paragraph.',
      'Second paragraph.\nline two.',
      'Third paragraph.',
    ]);
  });

  it('keeps fenced code blocks with blank lines intact (backticks and tildes)', () => {
    const backtick = 'Before.\n\n```ts\nconst a = 1;\n\nconst b = 2;\n```\n\nAfter.';
    expect(splitMarkdownBlocks(backtick)).toEqual([
      'Before.',
      '```ts\nconst a = 1;\n\nconst b = 2;\n```',
      'After.',
    ]);

    const tilde = 'Before.\n\n~~~py\ndef f():\n\n    return 1\n~~~\n\nAfter.';
    expect(splitMarkdownBlocks(tilde)).toEqual([
      'Before.',
      '~~~py\ndef f():\n\n    return 1\n~~~',
      'After.',
    ]);
  });

  it('handles longer outer fences containing shorter inner fences', () => {
    const md = [
      'Intro.',
      '',
      '````markdown',
      '```ts',
      'const x = 1;',
      '```',
      '',
      'Still inside outer fence.',
      '````',
      '',
      'Outro.',
    ].join('\n');

    expect(splitMarkdownBlocks(md)).toEqual([
      'Intro.',
      '````markdown\n```ts\nconst x = 1;\n```\n\nStill inside outer fence.\n````',
      'Outro.',
    ]);
  });

  it('keeps an unclosed trailing fenced code block as a single trailing block', () => {
    const md = 'Intro.\n\n```rust\nfn main() {\n\n    println!("hi");';
    expect(splitMarkdownBlocks(md)).toEqual([
      'Intro.',
      '```rust\nfn main() {\n\n    println!("hi");',
    ]);
  });

  it('keeps tight and loose ordered and unordered lists together', () => {
    const ordered = [
      'Steps:',
      '',
      '1. First item',
      '',
      '2. Second item',
      '   continued here',
      '',
      '3. Third item',
      '',
      'Done.',
    ].join('\n');

    expect(splitMarkdownBlocks(ordered)).toEqual([
      'Steps:',
      '1. First item\n\n2. Second item\n   continued here\n\n3. Third item',
      'Done.',
    ]);

    const unordered = [
      '- alpha',
      '',
      '- beta',
      '  - nested',
      '',
      '  continuation paragraph',
      '',
      'After list.',
    ].join('\n');

    expect(splitMarkdownBlocks(unordered)).toEqual([
      '- alpha\n\n- beta\n  - nested\n\n  continuation paragraph',
      'After list.',
    ]);
  });

  it('does not treat thematic breaks as list items', () => {
    const md = 'Above.\n\n---\n\nBelow.';
    expect(splitMarkdownBlocks(md)).toEqual(['Above.', '---', 'Below.']);
  });

  it('keeps indented fenced code blocks inside list items intact', () => {
    const md = [
      '1. Example:',
      '',
      '   ```js',
      '   const a = 1;',
      '',
      '   const b = 2;',
      '   ```',
      '',
      '2. Next item',
      '',
      'After.',
    ].join('\n');

    expect(splitMarkdownBlocks(md)).toEqual([
      '1. Example:\n\n   ```js\n   const a = 1;\n\n   const b = 2;\n   ```\n\n2. Next item',
      'After.',
    ]);
  });

  it('keeps GFM tables, blockquotes, and headings properly grouped', () => {
    const md = [
      '# Title',
      '',
      '> quote line 1',
      '>',
      '> quote line 2',
      '',
      '| A | B |',
      '| - | - |',
      '| 1 | 2 |',
      '',
      'Setext',
      '===',
      '',
      'End.',
    ].join('\n');

    expect(splitMarkdownBlocks(md)).toEqual([
      '# Title',
      '> quote line 1\n>\n> quote line 2',
      '| A | B |\n| - | - |\n| 1 | 2 |',
      'Setext\n===',
      'End.',
    ]);
  });

  it('keeps contiguous blockquotes separated by blank line together', () => {
    const md = '> first\n\n> second\n\nParagraph.';
    expect(splitMarkdownBlocks(md)).toEqual(['> first\n\n> second', 'Paragraph.']);
  });

  it('falls back to a single block when reference link or footnote definitions exist', () => {
    const refMd = 'See [docs][1].\n\nMore text.\n\n[1]: https://example.com';
    expect(splitMarkdownBlocks(refMd)).toEqual([refMd]);

    const fnMd = 'Claim[^1].\n\nAnother paragraph.\n\n[^1]: Footnote body.';
    expect(splitMarkdownBlocks(fnMd)).toEqual([fnMd]);
  });

  it('ignores reference-like lines inside fenced code blocks', () => {
    const md = 'Intro.\n\n```md\n[not-a-ref]: https://example.com\n```\n\nOutro.';
    expect(splitMarkdownBlocks(md)).toEqual([
      'Intro.',
      '```md\n[not-a-ref]: https://example.com\n```',
      'Outro.',
    ]);
  });

  it('keeps completed blocks byte-for-byte identical while streaming', () => {
    const full = [
      '# Streaming Report',
      '',
      'First paragraph with **bold** text.',
      '',
      '```ts',
      'export function add(a: number, b: number) {',
      '',
      '  return a + b;',
      '}',
      '```',
      '',
      '1. One',
      '',
      '2. Two',
      '',
      'Final paragraph.',
    ].join('\n');

    const prevCompleted: string[] = [];
    for (let len = 1; len <= full.length; len += 3) {
      const slice = full.slice(0, len);
      const blocks = splitMarkdownBlocks(slice);
      for (let i = 0; i < prevCompleted.length; i++) {
        expect(blocks[i]).toBe(prevCompleted[i]);
      }
      if (blocks.length > 1) {
        for (let i = prevCompleted.length; i < blocks.length - 1; i++) {
          const completed = blocks[i];
          if (completed !== undefined) prevCompleted.push(completed);
        }
      }
    }

    expect(splitMarkdownBlocks(full)).toEqual([
      '# Streaming Report',
      'First paragraph with **bold** text.',
      '```ts\nexport function add(a: number, b: number) {\n\n  return a + b;\n}\n```',
      '1. One\n\n2. Two',
      'Final paragraph.',
    ]);
  });
});
