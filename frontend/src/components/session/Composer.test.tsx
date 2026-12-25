import { renderToStaticMarkup } from 'react-dom/server';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { AttachmentStrip } from './Attachments';
import { Composer, estimateDraftTokens, isCompactToolbar } from './Composer';
import { QueuedMessages } from './QueuedMessages';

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
    expect(html).toMatch(/disabled=""[^>]*aria-label="Steer"/);

    const emptyRunning = renderToStaticMarkup(
      <Composer running disabled onSend={() => true} onStop={() => undefined} draftKey="draft.empty-run" />,
    );
    expect(emptyRunning).toMatch(/disabled=""[^>]*aria-label="Stop"/);
  });

  it('uses §6.5 card styling, placeholder, 48px min-height, and 32px round primary button', () => {
    stubLocalStorage();
    const html = renderToStaticMarkup(
      <Composer running={false} onSend={() => true} onStop={() => undefined} draftKey="draft.style" />,
    );
    expect(html).toContain('max-w-[46rem] rounded-xl border bg-chat-composer-surface p-1.5');
    expect(html).toContain('min-h-[48px]');
    expect(html).toContain('placeholder="Ask anything, @ to mention files, / for commands"');
    expect(html).toContain('h-8 w-8');
    expect(html).toContain('aria-label="Send"');
  });

  it('disables only sending when sendDisabled is set so the model picker stays usable', () => {
    stubLocalStorage({ 'draft.blocked': 'Hello' });
    const html = renderToStaticMarkup(
      <Composer
        running={false}
        sendDisabled
        leftToolbar={<button type="button">Model picker</button>}
        onSend={() => true}
        onStop={() => undefined}
        draftKey="draft.blocked"
      />,
    );
    const sendButton = html.match(/<button[^>]*aria-label="Send"[^>]*>/)?.[0] ?? '';
    expect(sendButton).toContain('disabled=""');
    expect(html).not.toMatch(/<textarea[^>]*disabled=""/);
    expect(html).toContain('>Model picker<');
  });

  it('uses text-accent-fg (not text-white) on the accent-filled primary Send button', () => {
    stubLocalStorage({ 'draft.send': 'Ready to send' });
    const html = renderToStaticMarkup(
      <Composer running={false} onSend={() => true} onStop={() => undefined} draftKey="draft.send" />,
    );
    const sendButton = html.match(/<button[^>]*aria-label="Send"[^>]*>/)?.[0] ?? '';
    expect(sendButton).toContain('bg-accent');
    expect(sendButton).toContain('text-accent-fg');
    expect(sendButton).not.toContain('text-white');
  });

  it('moves low-priority toolbar controls into overflow menu when narrow', () => {
    stubLocalStorage();
    expect(isCompactToolbar(320)).toBe(true);
    expect(isCompactToolbar(640)).toBe(false);

    const wide = renderToStaticMarkup(
      <Composer
        running={false}
        onSend={() => true}
        onStop={() => undefined}
        draftKey="draft.wide"
        lowPriorityToolbar={<span>BranchCtl</span>}
        defaultCompactToolbar={false}
      />,
    );
    expect(wide).toContain('BranchCtl');
    expect(wide).not.toContain('aria-label="More options"');

    const narrow = renderToStaticMarkup(
      <Composer
        running={false}
        onSend={() => true}
        onStop={() => undefined}
        draftKey="draft.narrow"
        lowPriorityToolbar={<span>BranchCtl</span>}
        defaultCompactToolbar
      />,
    );
    expect(narrow).not.toContain('BranchCtl');
    expect(narrow).toContain('aria-label="More options"');

    const narrowDisabled = renderToStaticMarkup(
      <Composer
        running={false}
        disabled
        onSend={() => true}
        onStop={() => undefined}
        draftKey="draft.narrow-disabled"
        lowPriorityToolbar={<span>BranchCtl</span>}
        defaultCompactToolbar
      />,
    );
    const overflowBtn = narrowDisabled.match(/<button[^>]*aria-label="More options"[^>]*>/)?.[0] ?? '';
    expect(overflowBtn).toContain('disabled=""');
    expect(overflowBtn).toContain('disabled:opacity-40');
    expect(overflowBtn).toContain('disabled:cursor-not-allowed');
  });

  it('renders queued message cards above the composer with Steer now, Edit, and Remove', () => {
    stubLocalStorage();
    const html = renderToStaticMarkup(
      <Composer
        running
        onSend={() => true}
        onStop={() => undefined}
        draftKey="draft.queued"
        queuedMessages={[{ key: 'q1', text: 'Run tests after this' }]}
        onSteerQueued={() => undefined}
        onEditQueued={() => undefined}
        onRemoveQueued={() => undefined}
      />,
    );
    expect(html).toContain('data-testid="queued-messages"');
    expect(html).toContain('lucide-list-end');
    expect(html).toContain('Run tests after this');
    expect(html).toContain('Steer now');
    expect(html).toContain('aria-label="Edit queued message"');
    expect(html).toContain('aria-label="Remove queued message"');

    expect(renderToStaticMarkup(<QueuedMessages items={[]} />)).toBe('');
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
