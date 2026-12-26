import { describe, expect, it } from 'vitest';
import { handoffPreset } from './handoffPreset';

const usable = () => true;
const fresh = { usable, picked: false, remembered: true };

describe('handoffPreset', () => {
  it('preselects the Private model for a Private chat, over a remembered one', () => {
    expect(handoffPreset({ section: 'private', model: 'a/private' }, fresh)).toEqual({
      section: 'private',
      privateModel: 'a/private',
      select: 'a/private',
    });
    expect(handoffPreset({ section: 'private', model: null }, fresh).select).toBeNull();
  });

  it('never replaces a model picked by hand', () => {
    const picked = { ...fresh, picked: true };
    expect(handoffPreset({ section: 'private', model: 'a/private' }, picked)).not.toHaveProperty('select');
    expect(handoffPreset('failed', picked)).not.toHaveProperty('select');
  });

  it('clears the preselection when the chat’s section is not known', () => {
    expect(handoffPreset('failed', fresh)).toEqual({ section: 'unknown', privateModel: null, select: null });
  });

  it('keeps a remembered model for a General chat', () => {
    expect(handoffPreset({ model: 'a/general' }, fresh)).not.toHaveProperty('select');
    expect(handoffPreset({ model: 'a/general' }, { ...fresh, remembered: false }).select).toBe('a/general');
  });
});
