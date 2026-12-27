import { describe, expect, it } from 'vitest';
import { folderName } from '../components/bots/access/FolderPath';
import { shortPath } from '../components/session/tools/fileChanges';
import { findImagePaths, localImagePath } from './imagePaths';
import { paletteKeys, sendKeys } from './keyNames';

describe('Windows paths in the page', () => {
  it('splits shared folders and changed files', () => {
    expect(folderName('C:\\Users\\me\\docs')).toEqual({ name: 'docs', parent: 'C:\\Users\\me' });
    expect(folderName('/home/me/docs/')).toEqual({ name: 'docs/', parent: '/home/me' });
    expect(shortPath('C:\\a\\b\\c\\d.ts')).toBe('…\\b\\c\\d.ts');
    expect(shortPath('/a/b/c/d.ts')).toBe('…/b/c/d.ts');
  });

  it('finds pictures by drive and share paths', () => {
    expect(findImagePaths('saved C:/t/a.png and \\\\srv\\share\\b.png')).toEqual(['C:/t/a.png', '\\\\srv\\share\\b.png']);
    expect(findImagePaths('path:/tmp/a.png')).toEqual(['/tmp/a.png']);
    expect(findImagePaths('see https://example.com/a.png')).toEqual([]);
    expect(localImagePath('\\\\srv\\share\\b.png')).toBe('\\\\srv\\share\\b.png');
  });
});

describe('key names', () => {
  it('follow the browser', () => {
    expect([paletteKeys(true), paletteKeys(false)]).toEqual(['⌘K', 'Ctrl+K']);
    expect([sendKeys(true), sendKeys(false)]).toEqual(['Cmd+Enter', 'Ctrl+Enter']);
  });
});
