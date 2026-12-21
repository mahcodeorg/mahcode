import { describe, expect, it } from 'vitest';
import { matchWorkspaceShortcut } from './keymap';

describe('matchWorkspaceShortcut (§8)', () => {
  it('matches Cmd/Ctrl shortcuts across macOS and Linux', () => {
    expect(matchWorkspaceShortcut({ key: 'k', metaKey: true })).toBe('palette');
    expect(matchWorkspaceShortcut({ key: 'K', ctrlKey: true })).toBe('palette');
    expect(matchWorkspaceShortcut({ key: 'n', ctrlKey: true })).toBe('new-workspace');
    expect(matchWorkspaceShortcut({ key: '\\', metaKey: true })).toBe('split-right');
    expect(matchWorkspaceShortcut({ key: '\\', metaKey: true, shiftKey: true })).toBe('split-down');
    expect(matchWorkspaceShortcut({ key: 'w', ctrlKey: true })).toBe('close-tab');
    expect(matchWorkspaceShortcut({ key: ']', metaKey: true })).toBe('next-group');
    expect(matchWorkspaceShortcut({ key: '[', metaKey: true })).toBe('prev-group');
    expect(matchWorkspaceShortcut({ key: 'b', ctrlKey: true })).toBe('toggle-sidebar');
    expect(matchWorkspaceShortcut({ key: 'l', ctrlKey: true })).toBe('toggle-right-panel');
    expect(matchWorkspaceShortcut({ key: 'j', ctrlKey: true })).toBeNull();
    expect(matchWorkspaceShortcut({ key: 't', metaKey: true, shiftKey: true })).toBe('reopen-tab');
    expect(matchWorkspaceShortcut({ key: '|', metaKey: true, shiftKey: true })).toBe('split-down');
    expect(matchWorkspaceShortcut({ key: 'Tab', ctrlKey: true })).toBe('next-tab');
    expect(matchWorkspaceShortcut({ key: 'Tab', ctrlKey: true, shiftKey: true })).toBe('prev-tab');
  });

  it('ignores unmodified keys and Alt combos', () => {
    expect(matchWorkspaceShortcut({ key: 'k' })).toBeNull();
    expect(matchWorkspaceShortcut({ key: 'k', ctrlKey: true, altKey: true })).toBeNull();
    expect(matchWorkspaceShortcut({ key: 'x', ctrlKey: true })).toBeNull();
  });
});
