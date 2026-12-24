import { useMemo } from 'react';
import type { BotView } from '../../api/bots';
import type { ProjectRecord } from '../../api/types';
import { personalProjects } from './personalProjects';

export interface PersonalProjects {
  /** Real projects followed by the personal bots' folders, for path lookups. */
  allProjects: ProjectRecord[];
  /** Project ids owned by personal bots. */
  ids: ReadonlySet<string>;
}

/** Keeps its result stable while the bots' folders and names do not change. */
export function usePersonalProjects(
  bots: readonly BotView[],
  projects: ProjectRecord[],
): PersonalProjects {
  const key = JSON.stringify(personalProjects(bots));
  return useMemo(() => {
    const own = JSON.parse(key) as ProjectRecord[];
    return {
      allProjects: own.length > 0 ? [...projects, ...own] : projects,
      ids: new Set(own.map((p) => p.id)),
    };
  }, [key, projects]);
}
