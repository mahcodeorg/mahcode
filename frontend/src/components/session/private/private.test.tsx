import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import type { ApiClient } from '../../../api/http';
import { PrivateChatSetting } from './PrivateChatSetting';
import { PRIVATE_TITLE, PrivateChatView } from './PrivateChatView';

const api = {} as ApiClient;

describe('private chat', () => {
  it('shows the sentence and status, and stop only while working', () => {
    const idle = renderToStaticMarkup(
      <PrivateChatView status="idle" running={false} compacting={false} onStop={() => {}} />,
    );
    expect(idle).toContain(PRIVATE_TITLE);
    expect(idle).toContain('not encrypted');
    expect(idle).toContain('Idle');
    expect(idle).not.toContain('Stop');
    const busy = renderToStaticMarkup(
      <PrivateChatView status="running" running compacting={false} onStop={() => {}} />,
    );
    expect(busy).toContain('Working');
    expect(busy).toContain('Stop');
    const failed = renderToStaticMarkup(
      <PrivateChatView status="faulted" running={false} compacting={false} onStop={() => {}} />,
    );
    expect(failed).toContain('Failed');
  });

  it('asks for the name before a private chat is made visible', () => {
    const off = renderToStaticMarkup(<PrivateChatSetting api={api} botId="b" name="Nova" isPrivate={false} />);
    expect(off).toContain('aria-checked="false"');
    expect(off).toContain('not encrypted');
    expect(off).not.toContain('Make visible');
    const confirming = renderToStaticMarkup(
      <PrivateChatSetting api={api} botId="b" name="Nova" isPrivate initialConfirming />,
    );
    expect(confirming).toContain('<strong>Nova</strong>');
    // Disabled until the name is typed.
    expect(confirming).toMatch(/disabled=""[^>]*>Make visible/);
  });
});
