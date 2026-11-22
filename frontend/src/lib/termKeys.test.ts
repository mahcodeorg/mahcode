import { describe, expect, it } from 'vitest';
import { applyModifiers, ctrlChar, EXTRA_KEYS, keySequence, NO_MODIFIERS } from './termKeys';

const CTRL = { ctrl: true, alt: false };
const ALT = { ctrl: false, alt: true };
const BOTH = { ctrl: true, alt: true };

describe('ctrlChar', () => {
  it('maps letters (either case) and C0 punctuation to control codes', () => {
    expect(ctrlChar('c')).toBe('\x03');
    expect(ctrlChar('C')).toBe('\x03');
    expect(ctrlChar('z')).toBe('\x1a');
    expect(ctrlChar('[')).toBe('\x1b');
    expect(ctrlChar('\\')).toBe('\x1c');
    expect(ctrlChar(' ')).toBe('\x00');
    expect(ctrlChar('/')).toBe('\x1f');
    expect(ctrlChar('?')).toBe('\x7f');
  });

  it('leaves characters without a control form unchanged', () => {
    expect(ctrlChar('1')).toBe('1');
    expect(ctrlChar('é')).toBe('é');
    expect(ctrlChar('ab')).toBe('ab');
  });
});

describe('applyModifiers', () => {
  it('passes data through when nothing is armed', () => {
    expect(applyModifiers('a', NO_MODIFIERS)).toBe('a');
  });

  it('applies ctrl, alt (ESC prefix) and both to one character', () => {
    expect(applyModifiers('c', CTRL)).toBe('\x03');
    expect(applyModifiers('b', ALT)).toBe('\x1bb');
    expect(applyModifiers('x', BOTH)).toBe('\x1b\x18');
  });

  it('does not modify multi-character input', () => {
    expect(applyModifiers('hello', CTRL)).toBe('hello');
    expect(applyModifiers('\x1b[A', ALT)).toBe('\x1b[A');
  });

  it('treats an astral character as one character', () => {
    expect(applyModifiers('😀', ALT)).toBe('\x1b😀');
  });
});

describe('keySequence', () => {
  it('sends normal and application-mode cursor keys', () => {
    expect(keySequence('up')).toBe('\x1b[A');
    expect(keySequence('left')).toBe('\x1b[D');
    expect(keySequence('up', NO_MODIFIERS, true)).toBe('\x1bOA');
    expect(keySequence('home')).toBe('\x1b[H');
    expect(keySequence('end', NO_MODIFIERS, true)).toBe('\x1bOF');
  });

  it('encodes modifiers with the xterm parameter', () => {
    expect(keySequence('right', CTRL)).toBe('\x1b[1;5C');
    expect(keySequence('left', ALT, true)).toBe('\x1b[1;3D');
    expect(keySequence('up', BOTH)).toBe('\x1b[1;7A');
    expect(keySequence('pgup')).toBe('\x1b[5~');
    expect(keySequence('pgdn', CTRL)).toBe('\x1b[6;5~');
  });

  it('handles Esc, Tab and symbol keys', () => {
    expect(keySequence('esc')).toBe('\x1b');
    expect(keySequence('esc', ALT)).toBe('\x1b\x1b');
    expect(keySequence('tab')).toBe('\t');
    expect(keySequence('pipe')).toBe('|');
    expect(keySequence('tilde')).toBe('~');
    expect(keySequence('slash', CTRL)).toBe('\x1f');
    expect(keySequence('dash', ALT)).toBe('\x1b-');
  });

  it('returns nothing for the modifier keys themselves', () => {
    expect(keySequence('ctrl')).toBe('');
    expect(keySequence('alt')).toBe('');
  });

  it('covers every bar key with a sequence or a modifier', () => {
    for (const key of EXTRA_KEYS) {
      expect(Boolean(key.modifier) || keySequence(key.id).length > 0).toBe(true);
    }
  });
});
