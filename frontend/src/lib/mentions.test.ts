import { describe, expect, it } from 'vitest';
import {
  activeMention,
  activePathMention,
  applyMention,
  filterMentions,
  loadMentionCatalog,
  mentionMatches,
  type MentionItem,
} from './mentions';

describe('activeMention', () => {
  it('finds the token around the caret (TUI parity)', () => {
    const text = 'try @code-review please';
    const mention = activeMention(text, 14)!;
    expect(mention.query).toBe('code-review');
    expect(text.slice(mention.start, mention.end)).toBe('@code-review');
  });

  it('allows an empty token and excludes e-mail addresses', () => {
    expect(activeMention('use @ here', 5)?.query).toBe('');
    expect(activeMention('@', 1)).toEqual({ start: 0, end: 1, query: '' });
    expect(activeMention('mail a@b.com', 8)).toBeNull();
    expect(activeMention('v1.@x', 5)).toBeNull();
    expect(activeMention('ä@x', 3)).toBeNull();
  });

  it('closes once whitespace or other characters follow the @', () => {
    expect(activeMention('@foo bar', 8)).toBeNull();
    expect(activeMention('@foo/bar', 8)).toBeNull();
    expect(activeMention('no mention', 4)).toBeNull();
  });

  it('works after newlines, brackets and emoji', () => {
    expect(activeMention('line\n@ski', 9)?.query).toBe('ski');
    expect(activeMention('(@ab', 4)?.query).toBe('ab');
    const emoji = '😀 @sk';
    expect(activeMention(emoji, emoji.length)?.start).toBe(3);
  });
});

describe('filterMentions', () => {
  const items = ['review', 'code-review', 'reviewer-x', 'rust-verify', 'other'].map((name) => ({ name }));

  it('ranks prefix, then substring, then subsequence matches', () => {
    expect(filterMentions(items, 'rev').map((i) => i.name)).toEqual(['review', 'reviewer-x', 'code-review']);
    expect(filterMentions(items, 'rvfy').map((i) => i.name)).toEqual(['rust-verify']);
    expect(filterMentions(items, 'REV').length).toBe(3);
  });

  it('returns everything sorted for an empty query', () => {
    expect(filterMentions(items, '').map((i) => i.name)).toEqual(['code-review', 'other', 'review', 'reviewer-x', 'rust-verify']);
  });
});

describe('mentionMatches', () => {
  it('lists skills before agents', () => {
    const catalog: MentionItem[] = [
      { kind: 'agent', name: 'planner', description: '', source: 'user' },
      { kind: 'skill', name: 'plan-it', description: '', source: 'builtin' },
    ];
    expect(mentionMatches(catalog, 'pl').map((i) => i.kind)).toEqual(['skill', 'agent']);
  });
});

describe('applyMention', () => {
  it('inserts @name and a single trailing space like the TUI', () => {
    const text = 'use @rev now';
    const result = applyMention(text, activeMention(text, 8)!, 'review');
    expect(result).toEqual({ text: 'use @review now', cursor: 12 });
  });

  it('appends a space at the end of the buffer', () => {
    const result = applyMention('@', { start: 0, end: 1, query: '' }, 'automations');
    expect(result).toEqual({ text: '@automations ', cursor: 13 });
  });

  it('replaces the whole token when the caret is mid-word', () => {
    const text = '@revxyz';
    expect(applyMention(text, activeMention(text, 4)!, 'review').text).toBe('@review ');
  });

  it('inserts @path with trailing space for files and quotes paths with spaces', () => {
    const text = 'check @src/ma now';
    const mention = activePathMention(text, 13)!;
    expect(applyMention(text, mention, { kind: 'file', name: 'src/main.rs' })).toEqual({
      text: 'check @src/main.rs now',
      cursor: 19,
    });

    expect(applyMention('@my', { start: 0, end: 3, query: 'my' }, { kind: 'file', name: 'my folder/file name.ts' })).toEqual({
      text: '@"my folder/file name.ts" ',
      cursor: 26,
    });
  });

  it('inserts @path/ with no trailing space for directories', () => {
    expect(applyMention('@sr', { start: 0, end: 3, query: 'sr' }, { kind: 'dir', name: 'src' })).toEqual({
      text: '@src/',
      cursor: 5,
    });
    expect(applyMention('in @sr/sub rest', { start: 3, end: 10, query: 'sr/sub' }, { kind: 'dir', name: 'src/sub/' })).toEqual({
      text: 'in @src/sub/ rest',
      cursor: 12,
    });
  });
});

describe('activePathMention', () => {
  it('accepts path characters like /, ., +, and ~', () => {
    const text = 'open @src/lib/a.test+1.ts here';
    const mention = activePathMention(text, 25)!;
    expect(mention).toEqual({ start: 5, end: 25, query: 'src/lib/a.test+1.ts' });
  });

  it('finds the full path token when cursor is mid-token', () => {
    const text = 'edit @src/main.rs please';
    const mention = activePathMention(text, 12)!;
    expect(mention).toEqual({ start: 5, end: 17, query: 'src/main.rs' });
  });

  it('allows empty query right after @ and excludes email/word-glued tokens', () => {
    expect(activePathMention('@', 1)).toEqual({ start: 0, end: 1, query: '' });
    expect(activePathMention('use @ here', 5)).toEqual({ start: 4, end: 5, query: '' });
    expect(activePathMention('mail a@b.com', 12)).toBeNull();
    expect(activePathMention('v1.@src/a.rs', 12)).toBeNull();
    expect(activePathMention('ä@src', 5)).toBeNull();
  });

  it('closes on whitespace or a second @ before cursor', () => {
    expect(activePathMention('@src/main.rs ', 13)).toBeNull();
    expect(activePathMention('@foo@bar', 8)).toBeNull();
    expect(activePathMention('@src', 0)).toBeNull();
  });
});

describe('loadMentionCatalog', () => {
  it('merges skills and agents for the session', async () => {
    const calls: string[] = [];
    const items = await loadMentionCatalog(
      {
        listSkills: async (id) => (calls.push(`skills:${id}`), [{ name: 'automations', description: 'd', source: 'builtin' }]),
        listAgents: async (id) => (calls.push(`agents:${id}`), [{ name: 'planner', description: 'p', source: 'user' }]),
      },
      's1',
    );
    expect(calls).toEqual(['skills:s1', 'agents:s1']);
    expect(items).toEqual([
      { kind: 'skill', name: 'automations', description: 'd', source: 'builtin' },
      { kind: 'agent', name: 'planner', description: 'p', source: 'user' },
    ]);
  });

  it('keeps skills when the agents list fails, and rejects only when both fail', async () => {
    const fail = async () => {
      throw new Error('404 Not Found');
    };
    const skills = await loadMentionCatalog({ listSkills: async () => [{ name: 'a', description: '', source: 'user' }], listAgents: fail }, 's');
    expect(skills.map((i) => i.name)).toEqual(['a']);
    await expect(loadMentionCatalog({ listSkills: fail, listAgents: fail }, 's')).rejects.toThrow('404');
  });
});
