import { describe, expect, it } from 'vitest';
import { firstInstructionLine, summarizeInstructions } from './instructionSummary';

describe('firstInstructionLine', () => {
  it('skips headings, fences and rules and strips markdown markers', () => {
    const raw = '# Role\n\n---\n- **Ships** `builds` and [changelogs](https://x.test)\nMore';
    expect(firstInstructionLine(raw)).toBe('Ships builds and changelogs');
  });

  it('falls back to a heading when there is no body text', () => {
    expect(firstInstructionLine('## Release manager\n')).toBe('Release manager');
  });

  it('keeps leading numbers that are not list markers', () => {
    expect(firstInstructionLine('2 releases per week')).toBe('2 releases per week');
    expect(firstInstructionLine('1. Review every branch')).toBe('Review every branch');
  });

  it('is null without any text', () => {
    expect(firstInstructionLine('')).toBeNull();
    expect(firstInstructionLine(' \n```\n')).toBeNull();
    expect(firstInstructionLine(undefined)).toBeNull();
  });
});

describe('summarizeInstructions', () => {
  it('joins lines and truncates long text', () => {
    expect(summarizeInstructions('# Plan\n> Coordinate work')).toBe('Plan Coordinate work');
    const long = summarizeInstructions('word '.repeat(60));
    expect(long?.endsWith('…')).toBe(true);
    expect(long!.length).toBeLessThanOrEqual(128);
    expect(summarizeInstructions(null)).toBeNull();
  });
});
