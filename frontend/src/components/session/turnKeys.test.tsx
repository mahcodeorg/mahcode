// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { describe, expect, it } from 'vitest';
import type { TranscriptItem } from '../../session/state';
import { Transcript } from './Transcript';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const step = (key: string, content: string): TranscriptItem => ({
  kind: 'assistant',
  key,
  messageId: key,
  content,
  thinking: null,
  tools: [],
  streaming: false,
  thinkingDone: true,
  startedAt: null,
  durationMs: null,
});

describe('turns across older pages', () => {
  it('keeps the on-screen nodes when older steps and then the user message arrive', async () => {
    const host = document.body.appendChild(document.createElement('div'));
    const root = createRoot(host);
    const render = (items: TranscriptItem[]) =>
      act(async () => root.render(<Transcript items={items} running={false} retry={null} loaded hasMoreHistory />));
    const answer = () => [...host.querySelectorAll('p')].find((p) => p.textContent === 'the answer');

    await render([step('a3', 'the answer')]);
    const shown = answer();
    expect(shown).toBeTruthy();
    await render([step('a2', 'earlier'), step('a3', 'the answer')]);
    await render([{ kind: 'user', key: 'u1', text: 'question' }, step('a1', 'first'), step('a2', 'earlier'), step('a3', 'the answer')]);
    expect(answer()).toBe(shown);
    await act(async () => root.unmount());
  });
});
