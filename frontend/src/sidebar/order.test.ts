import { describe, expect, it } from 'vitest';
import { applyMove, fullOrder, sortByOrder, stepMove } from './order';

describe('order', () => {
  it('moves an id beside another, leaving the rest', () => {
    expect(applyMove(['a', 'h', 'b', 'c'], { id: 'c', targetId: 'a', place: 'before' })).toEqual(['c', 'a', 'h', 'b']);
    expect(applyMove(['a', 'b', 'c'], { id: 'a', targetId: 'b', place: 'after' })).toEqual(['b', 'a', 'c']);
    expect(applyMove(['a', 'b'], { id: 'a', targetId: 'gone', place: 'after' })).toEqual(['a', 'b']);
  });

  it('steps past the visible neighbour only', () => {
    expect(stepMove(['a', 'c'], 'c', -1)).toEqual({ id: 'c', targetId: 'a', place: 'before' });
    expect(stepMove(['a', 'c'], 'c', 1)).toBeNull();
  });

  it('appends unlisted ids and keeps unknown ones until over the cap', () => {
    expect(fullOrder(['x', 'b'], ['a', 'b'], 10)).toEqual(['x', 'b', 'a']);
    expect(fullOrder(['x', 'b', 'y'], ['a', 'b'], 3)).toEqual(['b', 'y', 'a']);
  });

  it('sorts listed items first and leaves the others as given', () => {
    expect(sortByOrder(['a', 'b', 'c', 'd'], ['c', 'a'], (s) => s)).toEqual(['c', 'a', 'b', 'd']);
  });
});
