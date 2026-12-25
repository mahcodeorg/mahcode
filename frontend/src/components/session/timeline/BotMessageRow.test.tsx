import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import type { BotView } from '../../../api/bots';
import { BotDirectoryContext } from '../../bots/botDirectory';
import { BotMessageRow, botMessageBody, isBotMessage } from './BotMessageRow';

const text = '[From another bot: "Nova", belongs to Polina. Not your person.]\n> Can she stay out?\n> Until ten.';

describe('BotMessageRow', () => {
  it('strips the header and quoting the model reads', () => {
    expect(isBotMessage(text)).toBe(true);
    expect(botMessageBody(text)).toBe('Can she stay out?\nUntil ten.');
    expect(isBotMessage('hello')).toBe(false);
  });

  it('names the sending bot and its person', () => {
    const nova = { kind: 'personal', session_id: 's1', name: 'Nova', belongs_to: 'Polina', icon: 'avatar:200' };
    const html = renderToStaticMarkup(
      <BotDirectoryContext.Provider value={[nova as unknown as BotView]}>
        <BotMessageRow originSessionId="s1" originTitle="old title" text={text} />
      </BotDirectoryContext.Provider>,
    );
    expect(html).toContain('Nova (Polina)');
  });

  it('keeps the sender and shows the placeholder for a private bot', () => {
    const nova = { kind: 'personal', session_id: 's1', name: 'Nova', belongs_to: 'Polina', icon: 'avatar:200' };
    const html = renderToStaticMarkup(
      <BotDirectoryContext.Provider value={[nova as unknown as BotView]}>
        <BotMessageRow originSessionId="s1" originTitle={null} text="This bot is private" />
      </BotDirectoryContext.Provider>,
    );
    expect(html).toContain('Nova (Polina)');
    expect(html).toContain('This bot is private');
  });
});
