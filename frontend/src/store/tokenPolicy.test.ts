import { describe, expect, it } from 'vitest';
import { canSendToken, isLoopbackHost } from './tokenPolicy';

describe('canSendToken', () => {
  it('allows https and wss anywhere', () => {
    expect(canSendToken('https://dev.example.com')).toBe(true);
    expect(canSendToken('wss://dev.example.com/api/ws')).toBe(true);
  });

  it('allows cleartext only to loopback', () => {
    expect(canSendToken('http://localhost:4040')).toBe(true);
    expect(canSendToken('http://127.0.0.1:4040')).toBe(true);
    expect(canSendToken('http://[::1]:4040')).toBe(true);
    expect(canSendToken('ws://127.0.0.1:4040/api/ws')).toBe(true);
    expect(canSendToken('http://192.168.1.10:4040')).toBe(false);
    expect(canSendToken('ws://10.0.0.2/api/ws')).toBe(false);
    expect(canSendToken('http://localhost.evil.com')).toBe(false);
    expect(canSendToken('http://127.0.0.2')).toBe(false);
  });

  it('rejects other schemes and garbage', () => {
    expect(canSendToken('ftp://localhost')).toBe(false);
    expect(canSendToken('not a url')).toBe(false);
  });

  it('matches loopback hostnames case-insensitively', () => {
    expect(isLoopbackHost('LocalHost')).toBe(true);
    expect(isLoopbackHost('example.com')).toBe(false);
  });
});
