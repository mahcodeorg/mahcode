import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { AttachmentFetcherContext } from './Attachments';
import { Transcript } from './Transcript';

const SID = '0f8fad5b-d9cb-469f-a165-70867728950e';
const IMG = '7c9e6679-7425-40de-944b-e07fc1f90ae7';
const PATH = `/home/u/.local/share/mahcode/transcripts/attachments/${SID}/${IMG}.png`;

function render(text: string): string {
  return renderToStaticMarkup(
    <AttachmentFetcherContext.Provider value={() => Promise.resolve(new Blob())}>
      <Transcript items={[{ kind: 'user', key: 'u1', text }]} running={false} retry={null} loaded />
    </AttachmentFetcherContext.Provider>,
  );
}

describe('Transcript user images', () => {
  it('renders attachment paths as image thumbnails instead of text', () => {
    const html = render(`what is this?\n\n${PATH}`);
    expect(html).toContain('what is this?');
    expect(html).not.toContain(PATH);
    expect(html).toContain('aria-label="Loading image"');
  });

  it('omits the text bubble for image-only messages', () => {
    const html = render(PATH);
    expect(html).toContain('aria-label="Loading image"');
    expect(html).not.toContain('rounded-br-md');
  });

  it('keeps plain messages as text', () => {
    const html = render('hello /tmp/a.png');
    expect(html).toContain('hello /tmp/a.png');
    expect(html).not.toContain('Loading image');
    expect(html).toContain('aria-label="Copy message"');
  });
});

describe('Transcript copy buttons', () => {
  it('renders a copy button for completed assistant messages but not while streaming', () => {
    const base = {
      kind: 'assistant' as const,
      key: 'a1',
      messageId: 'm1',
      startedAt: 1000,
      thinking: '',
      thinkingDone: true,
      content: 'Here is the answer',
      tools: [],
      durationMs: 1200,
    };
    const doneHtml = renderToStaticMarkup(
      <Transcript items={[{ ...base, streaming: false }]} running={false} retry={null} loaded />,
    );
    expect(doneHtml).toContain('aria-label="Copy message"');

    const streamingHtml = renderToStaticMarkup(
      <Transcript items={[{ ...base, streaming: true }]} running retry={null} loaded />,
    );
    expect(streamingHtml).not.toContain('aria-label="Copy message"');
  });
});
