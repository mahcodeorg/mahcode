import { describe, expect, it } from 'vitest';
import type { BotView } from '../../../api/bots';
import type { ToolCard } from '../../../session/state';
import { toolSegmentsWithMail } from './mailSegments';
import { sentMail } from './sentMail';

const bot = (id: string, kind: string, name: string, belongs_to?: string) =>
  ({ id, kind, name, belongs_to, session_id: `s-${id}`, icon: 'avatar:200' }) as unknown as BotView;
const bots = [bot('me', 'project', 'Me'), bot('mgr', 'project', 'Manager'), bot('p1', 'personal', 'Nova', 'Polina'), bot('p2', 'personal', 'Rex', 'Dad')];

const card = (over: Partial<ToolCard> = {}): ToolCard => ({
  callId: 'c1',
  name: 'mcp__local-mahcode__send_message',
  args: { session_id: 's-mgr', content: 'Done.' },
  output: '{"delivery":"queued"}',
  isError: false,
  completed: true,
  ...over,
});
const mine = (over?: Partial<ToolCard>) => sentMail(card(over), bots, 's-me');

describe('sentMail', () => {
  it('reads the send under any engine’s name for it', () => {
    for (const name of ['send_message', 'mcp__local-mahcode__send_message', 'local-mahcode.send_message', 'local-mahcode/send_message']) {
      expect(mine({ name })).toMatchObject({ name: 'Manager', body: 'Done.', state: 'sent', sessionId: 's-mgr' });
    }
    expect(mine({ name: 'call_mcp_tool', args: { ServerName: 'local-mahcode', ToolName: 'send_message', Arguments: { session_id: 's-mgr', content: 'Hi' } } })?.body).toBe('Hi');
    expect(mine({ args: '{"session_id":"s-mgr","content":"As text"}' })?.body).toBe('As text');
    expect(mine({ name: 'mcp__slack__send_message' })).toBeNull();
    expect(mine({ name: 'send_message', args: { Recipient: 'x', Message: 'y' } })).toBeNull();
  });

  it('shows the real state of the call', () => {
    expect(mine({ completed: false, output: null })?.state).toBe('sending');
    expect(mine({ interrupted: true, output: null })?.state).toBe('unconfirmed');
    expect(mine({ interrupted: true, steered: 'skipped', output: null })?.state).toBe('failed');
    expect(mine({ isError: true, output: 'MCP error -32602: session not found: s-mgr' })).toMatchObject({ state: 'failed', error: 'session not found: s-mgr' });
    expect(mine({ isError: true, output: '{"content":[{"type":"text","text":"model is busy"}]}' })?.error).toBe('model is busy');
  });

  it('leaves workers, itself and chats that are not a bot’s as tool rows', () => {
    const worker = { args: { session_id: 's-worker', content: 'Do it' } };
    expect(mine(worker)).toBeNull();
    expect(mine({ ...worker, isError: true, output: 'model is busy' })).toBeNull();
    expect(mine({ args: { session_id: 's-me', content: 'Note' } })).toBeNull();
    expect(sentMail(card(), bots, 's-worker')).toBeNull();
  });

  it('leaves a send to a session that does not exist as a tool row', () => {
    for (const output of ['session not found: gone', 'invalid session_id: gone']) {
      expect(mine({ args: { session_id: 'gone', content: 'Hello' }, isError: true, output })).toBeNull();
    }
  });

  it('says a known refusal plainly and keeps any other error', () => {
    const why = (output: string) => mine({ isError: true, output })?.error;
    expect(why('Not sent: 6 messages went between bots with no person writing. Stop here.')).toBe('Too many messages between bots without a person writing');
    expect(why('Error: Not sent: you already messaged Rex in this turn. Finish your turn.')).toBe('Already messaged them in this turn');
    expect(why('Not sent: you and Rex exchanged 10 messages in 10 minutes. Stop.')).toBe('Too many messages between these two bots just now');
    expect(why('`text` is longer than 4000 characters')).toBe('The message is longer than 4000 characters');
    expect(why('that is another personal bot: use `message_bot`')).toBe('This personal bot cannot be messaged this way');
    expect(why('MCP error -32602: session s-mgr has no running turn to steer; use mode "auto"')).toBe('They had no running turn to add it to');
    expect(why('disk is full')).toBe('disk is full');
  });

  it('resolves message_bot by name or person', () => {
    const send = (to: string, over: Partial<ToolCard> = {}) =>
      sentMail(card({ name: 'mcp__local-mahcode__message_bot', args: { to, text: 'Yes' }, ...over }), bots, 's-p1');
    for (const to of ['Rex', 'rex (Dad)', 'Dad']) expect(send(to)).toMatchObject({ name: 'Rex (Dad)', sessionId: 's-p2' });
    expect(send('Nobody', { isError: true, output: 'no single bot matches `Nobody`' })).toMatchObject({ name: 'Nobody', state: 'failed', error: 'No single bot goes by that name' });
  });

  it('keeps a sent letter out of the quiet tool groups', () => {
    const quiet = (callId: string) => card({ callId, name: 'read', args: { path: 'a' } });
    const kinds = toolSegmentsWithMail([quiet('a'), card(), quiet('b')], bots, 's-me').map((segment) => segment.kind);
    expect(kinds).toHaveLength(3);
    expect(kinds[1]).toBe('mail');
  });
});
