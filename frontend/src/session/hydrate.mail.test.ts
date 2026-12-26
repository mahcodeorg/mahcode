import { describe, expect, it } from 'vitest';
import type { MessageRecord } from '../api/types';
import { hydrateSession } from './hydrate';
import { initialSessionState } from './state';

describe('hydrateSession sent mail', () => {
  it('keeps when a message was sent, so its card shows the time after a reload', () => {
    const at = '2026-12-26T19:59:30Z';
    const call = (id: string, tool_name: string) => ({ id, tool_name, arguments: {}, result: 'ok', is_error: false, created_at: at });
    const messages = [
      { id: 'a', role: 'assistant', content: '', created_at: at, tool_calls: [call('c1', 'mcp__local-mahcode__send_message'), call('c2', 'read')] },
    ] as unknown as MessageRecord[];
    const [item] = hydrateSession('s', messages, null, initialSessionState('s')).items;
    const tools = item?.kind === 'assistant' ? item.tools : [];
    expect(tools.map((tool) => tool.calledAt)).toEqual([Date.parse(at), undefined]);
  });
});
