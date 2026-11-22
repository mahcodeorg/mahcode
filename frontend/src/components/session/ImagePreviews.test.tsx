import type { ReactNode } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { ApiError } from '../../api/errors';
import { clearAttachmentCache, peekSessionImageUrl, sessionImageUrl } from '../../lib/attachmentCache';
import type { ToolCard as ToolCardState } from '../../session/state';
import { SessionImageFetcherContext, TranscriptSessionContext } from './ImagePreviews';
import { ToolCard } from './ToolCard';

const shot: ToolCardState = {
  callId: 'c1',
  name: 'screenshot',
  args: {},
  output: 'Saved screenshot to /tmp/foo.png',
  isError: false,
  completed: true,
};

function wrap(fetcher: (sid: string, path: string) => Promise<Blob>, node: ReactNode) {
  return renderToStaticMarkup(
    <SessionImageFetcherContext.Provider value={fetcher}>
      <TranscriptSessionContext.Provider value="s1">{node}</TranscriptSessionContext.Provider>
    </SessionImageFetcherContext.Provider>,
  );
}

afterEach(() => clearAttachmentCache());

describe('image previews in tool rows', () => {
  it('renders the image under a collapsed tool row once the fetch succeeds', async () => {
    const fetcher = vi.fn(async () => new Blob([new Uint8Array([1, 2])], { type: 'image/png' }));
    // Before loading: a spinner placeholder.
    expect(wrap(fetcher, <ToolCard card={shot} />)).toContain('Loading image');
    await sessionImageUrl(fetcher, 's1', '/tmp/foo.png');
    const html = wrap(fetcher, <ToolCard card={shot} />);
    expect(fetcher).toHaveBeenCalledWith('s1', '/tmp/foo.png');
    expect(html).toContain('aria-expanded="false"');
    expect(html).toMatch(/<img src="blob:[^"]+" alt="foo.png"/);
  });

  it('renders nothing after a 404', async () => {
    const fetcher = vi.fn(async () => {
      throw new ApiError('image not found', 404);
    });
    await expect(sessionImageUrl(fetcher, 's1', '/tmp/foo.png')).rejects.toThrow();
    const html = wrap(fetcher, <ToolCard card={shot} />);
    expect(html).not.toContain('<img');
    expect(html).not.toContain('Loading image');
    expect(html).not.toContain('aria-label="Images"');
  });

  it('retries after a network error instead of hiding the image for good', async () => {
    let calls = 0;
    const fetcher = vi.fn(async () => {
      calls += 1;
      if (calls === 1) throw new TypeError('Failed to fetch');
      return new Blob([new Uint8Array([1])], { type: 'image/png' });
    });
    await expect(sessionImageUrl(fetcher, 's1', '/tmp/foo.png')).rejects.toThrow();
    expect(peekSessionImageUrl('s1', '/tmp/foo.png')).toBeUndefined();
    await expect(sessionImageUrl(fetcher, 's1', '/tmp/foo.png')).resolves.toMatch(/^blob:/);
    expect(fetcher).toHaveBeenCalledTimes(2);
  });

  it('never previews shell output', () => {
    const fetcher = vi.fn(async () => new Blob());
    const bash = { ...shot, name: 'Bash', args: { command: 'ls' } };
    expect(wrap(fetcher, <ToolCard card={bash} />)).not.toContain('Loading image');
  });

  it('skips errored or running tools', () => {
    const fetcher = vi.fn(async () => new Blob());
    expect(wrap(fetcher, <ToolCard card={{ ...shot, isError: true }} />)).not.toContain('Loading image');
    expect(wrap(fetcher, <ToolCard card={{ ...shot, completed: false }} />)).not.toContain('Loading image');
  });
});
