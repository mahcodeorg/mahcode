import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { Markdown } from './Markdown';

describe('Markdown links', () => {
  it('renders stripped file:// links as styled spans instead of dead <a> tags', () => {
    const html = renderToStaticMarkup(<Markdown text="See [SessionMenu.tsx](file:///tmp/SessionMenu.tsx)" />);
    expect(html).not.toContain('<a ');
    expect(html).toContain('<span');
    expect(html).toContain('SessionMenu.tsx');
  });

  it('renders https:// links as external anchors', () => {
    const html = renderToStaticMarkup(<Markdown text="Visit [Docs](https://example.com)" />);
    expect(html).toContain('<a ');
    expect(html).toContain('href="https://example.com"');
    expect(html).toContain('target="_blank"');
  });

  it('renders a copy button inside fenced code blocks', () => {
    const html = renderToStaticMarkup(<Markdown text={'```\nhello world\n```'} />);
    expect(html).toContain('code-block');
    expect(html).toContain('aria-label="Copy code"');
    expect(html).toContain('>Copy<');
  });

  it('renders multi-block markdown with headings, paragraphs, code, lists, and tables', () => {
    const md = [
      '# Heading',
      '',
      'Intro with [link](https://example.com).',
      '',
      '```ts',
      'const value = 42;',
      '```',
      '',
      '1. First',
      '',
      '2. Second',
      '',
      '| Key | Val |',
      '| --- | --- |',
      '| a   | b   |',
    ].join('\n');

    const html = renderToStaticMarkup(<Markdown text={md} />);
    expect(html).toContain('<h1>Heading</h1>');
    expect(html).toContain('href="https://example.com"');
    expect(html).toContain('code-block');
    expect(html).toContain('<ol>');
    expect(html).toContain('First');
    expect(html).toContain('Second');
    expect(html).toContain('<div class="table-wrap"><table>');
  });
});
