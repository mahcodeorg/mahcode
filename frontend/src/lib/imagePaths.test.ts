import { describe, expect, it } from 'vitest';
import { findImagePaths, localImagePath, MAX_IMAGE_PREVIEWS, toolPreviewPath } from './imagePaths';

describe('findImagePaths', () => {
  it('finds a bare absolute path with trailing punctuation', () => {
    expect(findImagePaths('Saved screenshot to /tmp/foo.png.')).toEqual(['/tmp/foo.png']);
    expect(findImagePaths('done (/tmp/a.JPG), next')).toEqual(['/tmp/a.JPG']);
  });

  it('supports every extension case-insensitively', () => {
    const text = '/a/1.png /a/2.jpg /a/3.jpeg /a/4.gif /a/5.WebP /a/6.bmp /a/7.svg';
    expect(findImagePaths(text)).toEqual(['/a/1.png', '/a/2.jpg', '/a/3.jpeg', '/a/4.gif', '/a/5.WebP']);
  });

  it('handles quotes, backticks and file:// prefixes, including spaces when quoted', () => {
    expect(findImagePaths('see `/Users/me/My Shots/s 1.png` and "/tmp/b.gif"')).toEqual([
      '/Users/me/My Shots/s 1.png',
      '/tmp/b.gif',
    ]);
    expect(findImagePaths('open file:///tmp/c.webp now')).toEqual(['/tmp/c.webp']);
    expect(findImagePaths('[shot](/tmp/d.png)')).toEqual(['/tmp/d.png']);
  });

  it('stops unquoted paths at whitespace', () => {
    expect(findImagePaths('/Users/me/My Shots/s.png')).toEqual([]);
  });

  it('ignores relative paths, URLs and non-terminal extensions', () => {
    expect(findImagePaths('src/foo.png https://x.com/a.png /tmp/a.png.bak ~/x.png')).toEqual([]);
  });

  it('supports Windows paths', () => {
    expect(findImagePaths('wrote C:\\Users\\me\\shot.png')).toEqual(['C:\\Users\\me\\shot.png']);
  });

  it('dedupes, keeps order and caps', () => {
    expect(findImagePaths('/b.png /a.png /b.png')).toEqual(['/b.png', '/a.png']);
    const many = Array.from({ length: 12 }, (_, i) => `/tmp/${i}.png`).join(' ');
    expect(findImagePaths(many)).toHaveLength(MAX_IMAGE_PREVIEWS);
  });

  it('excludes uploaded attachment paths', () => {
    const id = '0123abcd-0000-4000-8000-000000000000';
    expect(findImagePaths(`/home/u/.mahcode/attachments/${id}/${id}.png`)).toEqual([]);
  });
});

describe('localImagePath', () => {
  it('accepts absolute local image paths', () => {
    expect(localImagePath('/tmp/a.png')).toBe('/tmp/a.png');
    expect(localImagePath('/tmp/a.PNG?x=1#y')).toBe('/tmp/a.PNG');
    expect(localImagePath('file:///tmp/my%20shot.webp')).toBe('/tmp/my shot.webp');
    expect(localImagePath('file:///C:/x/a.jpg')).toBe('C:/x/a.jpg');
    expect(localImagePath('C:\\x\\a.jpeg')).toBe('C:\\x\\a.jpeg');
  });
  it('rejects everything else', () => {
    for (const s of ['a.png', './a.png', '//host/a.png', 'https://x/a.png', 'data:image/png;base64,A', '/tmp/a.txt', '', null]) {
      expect(localImagePath(s)).toBeNull();
    }
  });
});

describe('toolPreviewPath', () => {
  it('previews only image-producing tools', () => {
    expect(toolPreviewPath('Bash', 'wrote /tmp/a.png')).toBeNull();
    expect(toolPreviewPath('read', '/tmp/a.png')).toBeNull();
    expect(toolPreviewPath('mcp__yab-browser__screenshot', 'Saved /tmp/a.png and /tmp/b.png')).toBe('/tmp/a.png');
    expect(toolPreviewPath('capture_window', '/tmp/c.jpg')).toBe('/tmp/c.jpg');
  });
  it('skips long or empty output', () => {
    expect(toolPreviewPath('screenshot', `/tmp/a.png ${'x'.repeat(2000)}`)).toBeNull();
    expect(toolPreviewPath('screenshot', null)).toBeNull();
    expect(toolPreviewPath('screenshot', 'no image here')).toBeNull();
  });
});
