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
});
