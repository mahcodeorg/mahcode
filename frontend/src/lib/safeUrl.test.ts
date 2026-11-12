import { describe, expect, it } from 'vitest';
import { safeUrlTransform } from './safeUrl';

describe('safeUrlTransform', () => {
  it('keeps http, https, mailto and relative URLs', () => {
    expect(safeUrlTransform('https://example.com/a?b#c')).toBe('https://example.com/a?b#c');
    expect(safeUrlTransform('HTTP://example.com')).toBe('HTTP://example.com');
    expect(safeUrlTransform('mailto:a@b.c')).toBe('mailto:a@b.c');
    expect(safeUrlTransform('/docs/x.md')).toBe('/docs/x.md');
    expect(safeUrlTransform('#anchor')).toBe('#anchor');
    expect(safeUrlTransform('a/b:c')).toBe('a/b:c');
  });

  it('drops dangerous and unexpected schemes', () => {
    expect(safeUrlTransform('javascript:alert(1)')).toBe('');
    expect(safeUrlTransform('JaVaScRiPt:alert(1)')).toBe('');
    expect(safeUrlTransform('data:text/html,<script>')).toBe('');
    expect(safeUrlTransform('vbscript:x')).toBe('');
    expect(safeUrlTransform('xmpp:a@b')).toBe('');
    expect(safeUrlTransform('ircs://irc.example')).toBe('');
    expect(safeUrlTransform('file:///etc/passwd')).toBe('');
  });
});
