import { describe, expect, it } from 'vitest';
import { spliceDictation } from './useDictation';

describe('spliceDictation', () => {
  it('inserts at the caret with spaces only where words would touch', () => {
    expect(spliceDictation('Fix the bug', 11, 'in the parser')).toEqual({ text: 'Fix the bug in the parser', caret: 25 });
    expect(spliceDictation('Fix  bug', 4, 'the')).toEqual({ text: 'Fix the bug', caret: 7 });
    expect(spliceDictation('', 0, '  hello world ')).toEqual({ text: 'hello world', caret: 11 });
  });

  it('leaves the text alone for an empty transcript and clamps the caret', () => {
    expect(spliceDictation('abc', 99, '   ')).toEqual({ text: 'abc', caret: 3 });
  });
});
