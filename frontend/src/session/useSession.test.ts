import { describe, expect, it } from 'vitest';
import { shouldReloadOnAck } from './sessionSync';

describe('shouldReloadOnAck', () => {
  it('reloads on subscribed matching the session id', () => {
    expect(shouldReloadOnAck({ kind: 'subscribed', session_id: 's1' }, 's1', false)).toBe(true);
    expect(shouldReloadOnAck({ kind: 'subscribed', session_id: 's1' }, 's1', true)).toBe(true);
    expect(shouldReloadOnAck({ kind: 'subscribed', session_id: 's2' }, 's1', true)).toBe(false);
    expect(shouldReloadOnAck({ kind: 'subscribed', session_id: null }, 's1', true)).toBe(false);
  });

  it('reloads on watching while buffering so reconnects flush buffered events', () => {
    expect(shouldReloadOnAck({ kind: 'watching', session_ids: ['s1', 's2'] }, 's1', true)).toBe(true);
    expect(shouldReloadOnAck({ kind: 'watching', session_ids: ['s2'] }, 's1', true)).toBe(false);
  });

  it('does not reload on watching when not buffering (avoids duplicate fetch after mount)', () => {
    expect(shouldReloadOnAck({ kind: 'watching', session_ids: ['s1'] }, 's1', false)).toBe(false);
  });

  it('ignores non-ack messages', () => {
    expect(shouldReloadOnAck({ kind: 'pong' }, 's1', true)).toBe(false);
    expect(shouldReloadOnAck({ kind: 'message_accepted', message_id: 'm1' }, 's1', true)).toBe(false);
  });
});
