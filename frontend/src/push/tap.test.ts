import { describe, expect, it } from 'vitest';
import { relayServer } from './fake.testutil';
import { toPermission } from './native';
import { parsePushData, serverForMachine } from './tap';

const ID = '0b2f6a1e-9c4d-4f7a-8a11-1d2e3f4a5b6c';

describe('tapped notification', () => {
  it('reads the custom fields and ignores what names no session', () => {
    expect(parsePushData({ session_id: ID, machine_id: 'm', kind: 'permission' })).toEqual({ sessionId: ID, machineId: 'm' });
    for (const data of [null, {}, { session_id: ID }, { session_id: '../x', machine_id: 'm' }]) {
      expect(parsePushData(data)).toBeNull();
    }
  });

  it('finds the paired server by machine id, or none', () => {
    const revoked = { ...relayServer('a'), id: 'old', relaySecrets: undefined };
    const servers = [revoked, relayServer('a'), relayServer('b'), { id: 'd', name: 'd', baseUrl: 'http://h' }];
    expect(serverForMachine(servers, 'machine-a')?.id).toBe('a');
    expect(serverForMachine(servers, 'machine-b')?.id).toBe('b');
    expect(serverForMachine(servers, 'unknown')).toBeUndefined();
  });

  it('ignores a test push and the nil session', () => {
    expect(parsePushData({ session_id: '', machine_id: 'm', kind: 'test' })).toBeNull();
    expect(parsePushData({ session_id: ID, machine_id: 'm', kind: 'test' })).toBeNull();
    expect(parsePushData({ session_id: '00000000-0000-0000-0000-000000000000', machine_id: 'm' })).toBeNull();
  });

  it('finds a server added by address by the machine id it told, a usable relay entry first', () => {
    const lan = { id: 'lan', name: 'lan', baseUrl: 'http://10.0.0.2' };
    const known = { lan: 'machine-a' };
    expect(serverForMachine([lan], 'machine-a', known)?.id).toBe('lan');
    expect(serverForMachine([lan, relayServer('a')], 'machine-a', known)?.id).toBe('a');
    const dead = { ...relayServer('a'), relaySecrets: undefined };
    expect(serverForMachine([dead, lan], 'machine-a', known)?.id).toBe('lan');
  });
});

describe('system permission', () => {
  it('tells a refusal Android still asks about from a final one', () => {
    expect(['granted', 'prompt', 'denied', 'prompt-with-rationale'].map(toPermission)).toEqual([
      'granted',
      'prompt',
      'denied',
      'ask_again',
    ]);
  });
});
