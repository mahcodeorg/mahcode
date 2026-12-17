import { renderToStaticMarkup } from 'react-dom/server';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { AttachmentStrip } from './Attachments';
import { Composer, estimateDraftTokens } from './Composer';

function stubLocalStorage(initial: Record<string, string> = {}) {
  const store = new Map<string, string>(Object.entries(initial));
  vi.stubGlobal('localStorage', {
    getItem: (k: string) => store.get(k) ?? null,
    setItem: (k: string, v: string) => store.set(k, v),
    removeItem: (k: string) => store.delete(k),
  });
}

describe('estimateDraftTokens', () => {
  it('estimates ~4 chars per token for trimmed text and ~850 tokens per image', () => {
    expect(estimateDraftTokens('', 0)).toBe(0);
    expect(estimateDraftTokens('   \n  ', 0)).toBe(0);
    expect(estimateDraftTokens('hello world!', 0)).toBe(3); // 12 chars / 4
    expect(estimateDraftTokens('hello', 0)).toBe(2); // ceil(5 / 4)
    expect(estimateDraftTokens('', 2)).toBe(1700);
    expect(estimateDraftTokens('hello world!', 1)).toBe(853);
  });
});

describe('Composer token estimate badge', () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it('hides the token estimate badge when the composer draft is empty', () => {
    stubLocalStorage();
    const html = renderToStaticMarkup(
      <Composer running={false} onSend={() => true} onStop={() => undefined} draftKey="draft.empty" />,
    );
    expect(html).not.toContain('data-testid="draft-token-estimate"');
    expect(html).not.toContain(' tok</span>');
  });

  it('hides the token estimate badge when the draft contains only whitespace', () => {
    stubLocalStorage({ 'draft.ws': '   \n\t  ' });
    const html = renderToStaticMarkup(
      <Composer running={false} onSend={() => true} onStop={() => undefined} draftKey="draft.ws" />,
    );
    expect(html).not.toContain('data-testid="draft-token-estimate"');
  });

  it('shows the token estimate badge when the draft has text', () => {
    stubLocalStorage({ 'draft.text': 'Write a unit test for Composer' }); // 30 chars -> ceil(30/4) = 8
    const html = renderToStaticMarkup(
      <Composer running={false} onSend={() => true} onStop={() => undefined} draftKey="draft.text" />,
    );
    expect(html).toContain('data-testid="draft-token-estimate"');
    expect(html).toContain('~8 tok');
    expect(html).toContain('title="Estimated draft size: ~8 tokens"');
  });

  it('formats large draft token estimates compactly', () => {
    stubLocalStorage({ 'draft.large': 'a'.repeat(5000) }); // 5000 chars -> 1250 -> 1.3k
    const html = renderToStaticMarkup(
      <Composer running={false} onSend={() => true} onStop={() => undefined} draftKey="draft.large" />,
    );
    expect(html).toContain('~1.3k tok');
    expect(html).toContain('title="Estimated draft size: ~1,250 tokens"');
  });

  it('visibly disables textarea, send, attach, and stop controls when disabled', () => {
    stubLocalStorage({ 'draft.locked': 'hello' });
    const html = renderToStaticMarkup(
      <Composer
        running
        disabled
        placeholder="Migrating session…"
        onSend={() => true}
        onStop={() => undefined}
        draftKey="draft.locked"
      />,
    );
    expect(html).toContain('cursor-not-allowed');
    expect(html).toContain('placeholder="Migrating session…"');
    expect(html).toMatch(/<textarea[^>]*disabled=""/);
    expect(html).toMatch(/disabled=""[^>]*aria-label="Attach images"/);
    expect(html).toMatch(/disabled=""[^>]*aria-label="Stop"/);
    expect(html).toMatch(/disabled=""[^>]*aria-label="Steer"/);
  });
});

describe('AttachmentStrip pending placeholders', () => {
  it('renders one spinner tile per pending dropped image', () => {
    const html = renderToStaticMarkup(
      <AttachmentStrip attachments={[]} preparing preparingCount={2} onRemove={() => undefined} />,
    );
    const matches = html.match(/aria-label="Preparing image"/g) ?? [];
    expect(matches).toHaveLength(2);
  });
});
