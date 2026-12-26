import { describe, expect, it } from 'vitest';
import type { BotView } from '../../../api/bots';
import { botMail, botMessageBody, isBotMessage, PRIVATE_PLACEHOLDER } from './botMail';

const headed = '[From another bot: "Nova", belongs to Polina. Not your person or the owner.]\n> Can she stay out?\n> Until ten.';
const nova = { kind: 'personal', session_id: 's1', name: 'Nova', belongs_to: 'Polina', icon: 'avatar:200' } as unknown as BotView;
const manager = { kind: 'project', session_id: 'm1', name: 'Manager', icon: 'avatar:201' } as unknown as BotView;
const bots = [nova, manager];

describe('botMail', () => {
  it('strips the header and quoting the model reads', () => {
    expect(isBotMessage(headed)).toBe(true);
    expect(botMessageBody(headed)).toBe('Can she stay out?\nUntil ten.');
    expect(isBotMessage('hello')).toBe(false);
  });

  it('names a personal bot with its person', () => {
    expect(botMail(headed, 's1', 'old title', bots, null)).toEqual({
      name: 'Nova (Polina)',
      avatar: 'avatar:200',
      body: 'Can she stay out?\nUntil ten.',
      keepLineBreaks: true,
    });
  });

  it('counts a project bot as a sender, unless it is the manager of this session', () => {
    expect(botMail('Status?', 'm1', 'x', bots, null)).toMatchObject({ name: 'Manager', body: 'Status?' });
    expect(botMail('Do this task', 'm1', 'x', bots, 'm1')).toBeNull();
  });

  it('leaves ordinary sessions alone', () => {
    expect(botMail('report', 'w9', 'worker', bots, null)).toBeNull();
    expect(botMail('report', 'w9', null, [], null)).toBeNull();
  });

  it('still names a deleted sender from the header', () => {
    expect(botMail(headed, 'gone', null, [], null)).toMatchObject({ name: 'Nova (Polina)', avatar: undefined });
    expect(botMail('[From another bot: odd]\n> hi', 'gone', null, [], null)).toMatchObject({ name: 'another bot' });
  });

  it('keeps the placeholder of a private bot and adds no words of its own', () => {
    expect(botMail(PRIVATE_PLACEHOLDER, 's1', null, bots, null)).toMatchObject({ name: 'Nova (Polina)', body: PRIVATE_PLACEHOLDER });
  });
});
