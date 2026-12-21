import { describe, expect, it } from 'vitest';
import { applyRowClickSelection, EMPTY_SELECTION } from './selection';

const IDS = ['s1', 's2', 's3', 's4', 's5'];

describe('applyRowClickSelection', () => {
  it('returns null for a plain click', () => {
    const res = applyRowClickSelection(EMPTY_SELECTION, 's2', IDS, { shiftKey: false, metaKey: false, ctrlKey: false }, 's1');
    expect(res).toBeNull();
  });

  it('selects an inclusive range on shift+click using fallbackAnchor when no anchor is set', () => {
    const res = applyRowClickSelection(EMPTY_SELECTION, 's4', IDS, { shiftKey: true, metaKey: false, ctrlKey: false }, 's2');
    expect(res).not.toBeNull();
    expect([...res!.selected]).toEqual(['s2', 's3', 's4']);
    expect(res!.anchor).toBe('s2');
  });

  it('handles reverse shift+click range and preserves the original anchor', () => {
    const first = applyRowClickSelection(EMPTY_SELECTION, 's4', IDS, { shiftKey: true, metaKey: false, ctrlKey: false }, 's3')!;
    const second = applyRowClickSelection(first, 's1', IDS, { shiftKey: true, metaKey: false, ctrlKey: false }, 's3')!;
    expect([...second.selected]).toEqual(['s1', 's2', 's3']);
    expect(second.anchor).toBe('s3');
  });

  it('toggles individual items on meta/ctrl+click', () => {
    const first = applyRowClickSelection(EMPTY_SELECTION, 's2', IDS, { shiftKey: false, metaKey: true, ctrlKey: false }, null)!;
    expect([...first.selected]).toEqual(['s2']);
    const second = applyRowClickSelection(first, 's4', IDS, { shiftKey: false, metaKey: false, ctrlKey: true }, null)!;
    expect([...second.selected]).toEqual(['s2', 's4']);
    const third = applyRowClickSelection(second, 's2', IDS, { shiftKey: false, metaKey: true, ctrlKey: false }, null)!;
    expect([...third.selected]).toEqual(['s4']);
  });
});
