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
});

describe('system permission', () => {
  it('counts a refusal Android may still ask about as denied', () => {
    expect(['granted', 'prompt', 'denied', 'prompt-with-rationale'].map(toPermission)).toEqual([
      'granted',
      'prompt',
      'denied',
      'denied',
    ]);
  });
});
