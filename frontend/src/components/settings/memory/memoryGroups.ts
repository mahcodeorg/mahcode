import type { MemoryRecord } from '../../../api/memoryTypes';
import type { ProjectRecord } from '../../../api/types';

export interface MemoryGroup {
  /** `global` or `project:<id>`. */
  key: string;
  label: string;
  projectId: string | null;
  memories: MemoryRecord[];
}

const GLOBAL_KEY = 'global';

function rank(memory: MemoryRecord): number {
  return memory.status === 'pinned' ? 0 : 1;
}

/** Pinned first, then most recently confirmed. */
export function compareMemories(a: MemoryRecord, b: MemoryRecord): number {
  return rank(a) - rank(b) || b.last_confirmed_at.localeCompare(a.last_confirmed_at);
}

/**
 * Group memories by scope: Global (user scope) first, then one group per
 * project sorted by name. Unknown project ids keep their id as the label.
 */
export function groupMemories(memories: MemoryRecord[], projects: ProjectRecord[]): MemoryGroup[] {
  const groups = new Map<string, MemoryGroup>();
  for (const memory of memories) {
    const isProject = memory.scope === 'project' && memory.project_id;
    const key = isProject ? `project:${memory.project_id}` : GLOBAL_KEY;
    let group = groups.get(key);
    if (!group) {
      const name = isProject ? (projects.find((p) => p.id === memory.project_id)?.name ?? memory.project_id!) : 'Global';
      group = { key, label: name, projectId: isProject ? memory.project_id : null, memories: [] };
      groups.set(key, group);
    }
    group.memories.push(memory);
  }
  const list = [...groups.values()];
  for (const group of list) group.memories.sort(compareMemories);
  return list.sort((a, b) => {
    if (a.key === GLOBAL_KEY) return -1;
    if (b.key === GLOBAL_KEY) return 1;
    return a.label.localeCompare(b.label);
  });
}

/** Number of rows shown in a collapsed-by-default group before "Show all". */
export const GROUP_PREVIEW_COUNT = 8;

export function visibleMemories(group: MemoryGroup, expanded: boolean): MemoryRecord[] {
  return expanded ? group.memories : group.memories.slice(0, GROUP_PREVIEW_COUNT);
}
