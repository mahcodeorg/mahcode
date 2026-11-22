import type { ReactNode } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { ApiError } from '../../api/errors';
import { clearAttachmentCache, sessionImageUrl } from '../../lib/attachmentCache';
import { SessionImageFetcherContext, TranscriptSessionContext } from './ImagePreviews';
import { Markdown } from './Markdown';

type Fetcher = (sid: string, path: string) => Promise<Blob>;

function wrap(fetcher: Fetcher, node: ReactNode) {
  return renderToStaticMarkup(
    <SessionImageFetcherContext.Provider value={fetcher}>
      <TranscriptSessionContext.Provider value="s1">{node}</TranscriptSessionContext.Provider>
    </SessionImageFetcherContext.Provider>,
  );
}

const okFetcher = () => vi.fn<Fetcher>(async () => new Blob([new Uint8Array([1])], { type: 'image/png' }));

afterEach(() => clearAttachmentCache());

describe('markdown images', () => {
  it('loads local absolute images through the session image route', async () => {
    const fetcher = okFetcher();
    const md = 'Here:\n\n![The chart](/tmp/chart.png)';
    expect(wrap(fetcher, <Markdown text={md} />)).toContain('Loading image');
    await sessionImageUrl(fetcher, 's1', '/tmp/chart.png');
    const html = wrap(fetcher, <Markdown text={md} />);
    expect(html).toMatch(/<img src="blob:[^"]+" alt="The chart"/);
    expect(html).toContain('max-h-64');
    expect(html).toContain('>The chart</span>');
    expect(html).not.toMatch(/<p>[^]*<div/);
  });

  it('maps file:// sources to local paths', async () => {
    const fetcher = okFetcher();
    await sessionImageUrl(fetcher, 's1', '/tmp/a.png');
    expect(wrap(fetcher, <Markdown text="![](file:///tmp/a.png)" />)).toMatch(/<img src="blob:/);
  });

  it('falls back to alt text after a 404', async () => {
    const fetcher = vi.fn<Fetcher>(async () => {
      throw new ApiError('image not found', 404);
    });
    await expect(sessionImageUrl(fetcher, 's1', '/tmp/gone.png')).rejects.toThrow();
    const html = wrap(fetcher, <Markdown text="![old shot](/tmp/gone.png)" />);
    expect(html).not.toContain('<img');
    expect(html).toContain('old shot');
  });

  it('renders alt text only outside a transcript', () => {
    const html = renderToStaticMarkup(<Markdown text="![diagram](/tmp/d.png)" />);
    expect(html).not.toContain('<img');
    expect(html).toContain('diagram');
  });

  it('keeps http images, constrained and clickable', () => {
    const html = renderToStaticMarkup(<Markdown text="![logo](https://example.com/l.png)" />);
    expect(html).toContain('src="https://example.com/l.png"');
    expect(html).toContain('max-h-64');
    expect(html).toContain('<button');
  });

  it('renders alt text for relative and data sources', () => {
    for (const src of ['img/a.png', 'data:image/png;base64,AAAA', 'javascript:alert(1)']) {
      const html = renderToStaticMarkup(<Markdown text={`![alt-${src.length}](${src})`} />);
      expect(html).not.toContain('<img');
      expect(html).toContain(`alt-${src.length}`);
    }
  });

  it('still strips local paths from links', () => {
    const html = renderToStaticMarkup(<Markdown text="[shot](file:///tmp/a.png)" />);
    expect(html).not.toContain('href="file:');
  });
});
