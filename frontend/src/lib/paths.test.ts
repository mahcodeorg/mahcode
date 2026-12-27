import { describe, expect, it } from 'vitest';
import { baseName, exampleFolder, isAbsoluteServerPath, pathSeparator, pathSegments, serverOs, unquotePath } from './paths';

describe('server paths', () => {
  it('takes Windows forms on a Windows server only', () => {
    for (const path of ['C:\\x', 'c:/x', '\\\\server\\share\\x']) {
      expect(isAbsoluteServerPath(path, 'windows'), path).toBe(true);
      expect(isAbsoluteServerPath(path, 'linux'), path).toBe(false);
      expect(isAbsoluteServerPath(path, null), path).toBe(true);
    }
    expect(isAbsoluteServerPath('/home/me', 'linux')).toBe(true);
    expect(isAbsoluteServerPath('/home/me', 'windows')).toBe(false);
    for (const path of ['x', 'C:x', '\\x', './x', '']) expect(isAbsoluteServerPath(path, 'windows'), path).toBe(false);
  });

  it('removes one pair of quotes', () => {
    expect(unquotePath(' "C:\\a b" ')).toBe('C:\\a b');
    expect(unquotePath("'/a'")).toBe('/a');
    expect(unquotePath('"/a')).toBe('"/a');
    expect(unquotePath('"')).toBe('"');
  });

  it('names a folder by its last segment', () => {
    expect(baseName('C:\\test\\proj\\plain')).toBe('plain');
    expect(baseName('C:/test/plain/')).toBe('plain');
    expect(baseName('\\\\server\\share\\x\\')).toBe('x');
    expect(baseName('C:\\')).toBe('C:');
    expect(baseName('/home/me/app/')).toBe('app');
    expect(baseName('/')).toBe('/');
    // A backslash is part of the name on Linux and macOS.
    expect(baseName('/home/me/a\\b')).toBe('a\\b');
    expect(pathSegments('src\\lib\\a.ts')).toEqual(['src', 'lib', 'a.ts']);
    expect(pathSeparator('C:/a')).toBe('/');
    expect(pathSeparator('C:\\a')).toBe('\\');
  });

  it('gives an example that fits the server', () => {
    expect(exampleFolder('windows', 'code', 'app')).toBe('C:\\Users\\me\\code\\app');
    expect(exampleFolder('macos', 'code', 'app')).toBe('/Users/me/code/app');
    expect(exampleFolder('linux', 'code', 'app')).toBe('/home/me/code/app');
    expect(exampleFolder(null, 'code', 'app')).toBe('/home/me/code/app');
  });

  it('asks the server for its system, and copes with one that does not say', async () => {
    expect(await serverOs({ health: async () => ({ status: 'ok', version: '1', os: 'windows' }) })).toBe('windows');
    expect(await serverOs({ health: async () => ({ status: 'ok', version: '1' }) })).toBeNull();
    expect(await serverOs({ health: async () => Promise.reject(new Error('offline')) })).toBeNull();
  });
});
