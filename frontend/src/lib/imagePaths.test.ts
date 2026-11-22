import { describe, expect, it } from 'vitest';
import { findImagePaths, MAX_IMAGE_PREVIEWS } from './imagePaths';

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
