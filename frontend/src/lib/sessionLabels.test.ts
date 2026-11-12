import { describe, expect, it } from 'vitest';
import { compactTime, resumeCommand } from './sessionLabels';

describe('compactTime', () => {
  const now = Date.parse('2026-11-12T12:00:00Z');
  const ago = (seconds: number) => new Date(now - seconds * 1000).toISOString();

  it('formats compact relative times', () => {
    expect(compactTime(ago(10), now)).toBe('now');
    expect(compactTime(ago(5 * 60), now)).toBe('5m');
    expect(compactTime(ago(19 * 3600), now)).toBe('19h');
    expect(compactTime(ago(26 * 3600), now)).toBe('1d');
    expect(compactTime(ago(21 * 86400), now)).toBe('21d');
    expect(compactTime(ago(90 * 86400), now)).toBe('3mo');
    expect(compactTime(ago(800 * 86400), now)).toBe('2y');
    expect(compactTime(null, now)).toBe('');
    expect(compactTime('garbage', now)).toBe('');
  });
});

describe('resumeCommand', () => {
  it('omits --address when the daemon serves this page', () => {
    expect(resumeCommand('abc', 'http://127.0.0.1:4040', 'http://127.0.0.1:4040')).toBe('mahcode tui --session abc');
  });

  it('adds --address for a remote daemon', () => {
    expect(resumeCommand('abc', 'http://10.0.0.2:4040', 'http://localhost:5173')).toBe(
      'mahcode tui --session abc --address http://10.0.0.2:4040',
    );
    expect(resumeCommand('abc', 'http://10.0.0.2:4040', null)).toContain('--address');
  });
});
