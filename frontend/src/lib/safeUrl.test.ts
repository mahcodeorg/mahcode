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

describe('safeUrlTransform for local images', () => {
  const img = { tagName: 'img' };
  it('allows local absolute image paths only as img src', () => {
    expect(safeUrlTransform('/tmp/a.png', 'src', img)).toBe('/tmp/a.png');
    expect(safeUrlTransform('file:///tmp/a.png', 'src', img)).toBe('file:///tmp/a.png');
    expect(safeUrlTransform('C:\\shots\\a.JPG', 'src', img)).toBe('C:\\shots\\a.JPG');
  });

  it('keeps the link policy for href', () => {
    expect(safeUrlTransform('file:///tmp/a.png', 'href', { tagName: 'a' })).toBe('');
    expect(safeUrlTransform('file:///tmp/a.png', 'src', { tagName: 'a' })).toBe('');
    expect(safeUrlTransform('C:\\shots\\a.png', 'href', { tagName: 'a' })).toBe('');
  });

  it('still drops dangerous image sources', () => {
    expect(safeUrlTransform('javascript:alert(1)', 'src', img)).toBe('');
    expect(safeUrlTransform('data:image/png;base64,AAAA', 'src', img)).toBe('');
    expect(safeUrlTransform('file:///etc/passwd', 'src', img)).toBe('');
  });
});
