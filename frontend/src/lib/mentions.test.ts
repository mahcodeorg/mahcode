import { describe, expect, it } from 'vitest';
import { activeMention, applyMention, filterMentions, loadMentionCatalog, mentionMatches, type MentionItem } from './mentions';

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
