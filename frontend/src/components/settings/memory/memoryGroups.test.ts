import { describe, expect, it } from 'vitest';
import type { MemoryRecord } from '../../../api/memoryTypes';
import type { ProjectRecord } from '../../../api/types';
import { GROUP_PREVIEW_COUNT, groupMemories, visibleMemories } from './memoryGroups';

const PROJECTS = [
  { id: 'p1', name: 'zeta' },
  { id: 'p2', name: 'alpha' },
] as ProjectRecord[];

function mem(id: string, patch: Partial<MemoryRecord> = {}): MemoryRecord {
  return {
    id,
    scope: 'global',
    project_id: null,
    kind: 'other',
    content: id,
    evidence_json: '[]',
    confidence: 1,
    confirm_count: 1,
    status: 'active',
    source: 'reflection',
    superseded_by: null,
    created_at: '2026-01-01T00:00:00Z',
    updated_at: '2026-01-01T00:00:00Z',
    last_confirmed_at: '2026-01-01T00:00:00Z',
    ...patch,
  };
}

describe('groupMemories', () => {
  it('puts Global first, then projects by name, with counts', () => {
    const groups = groupMemories(
      [
        mem('a', { scope: 'project', project_id: 'p1' }),
        mem('b'),
        mem('c', { scope: 'project', project_id: 'p2' }),
        mem('d', { scope: 'project', project_id: 'p1' }),
      ],
      PROJECTS,
    );
    expect(groups.map((g) => g.label)).toEqual(['Global', 'alpha', 'zeta']);
    expect(groups.map((g) => g.memories.length)).toEqual([1, 1, 2]);
  });

  it('falls back to the project id and sorts pinned then newest', () => {
    const groups = groupMemories(
      [
        mem('old', { scope: 'project', project_id: 'gone', last_confirmed_at: '2026-01-01T00:00:00Z' }),
        mem('new', { scope: 'project', project_id: 'gone', last_confirmed_at: '2026-02-01T00:00:00Z' }),
        mem('pin', { scope: 'project', project_id: 'gone', status: 'pinned' }),
      ],
      [],
    );
    expect(groups[0]!.label).toBe('gone');
    expect(groups[0]!.memories.map((m) => m.id)).toEqual(['pin', 'new', 'old']);
  });

  it('previews a limited number of rows until expanded', () => {
    const many = Array.from({ length: GROUP_PREVIEW_COUNT + 3 }, (_, i) => mem(`m${i}`));
    const [group] = groupMemories(many, []);
    expect(visibleMemories(group!, false)).toHaveLength(GROUP_PREVIEW_COUNT);
    expect(visibleMemories(group!, true)).toHaveLength(GROUP_PREVIEW_COUNT + 3);
  });
});
