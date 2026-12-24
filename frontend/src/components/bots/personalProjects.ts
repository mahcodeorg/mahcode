// A personal bot owns a project that the daemon leaves out of project lists.
// The apps still need its folder (files, attachments, paths), so they rebuild a
// lookup record from the bot.

import { isPersonalBot, type BotView } from '../../api/bots';
import type { ProjectRecord } from '../../api/types';

export function personalProjects(bots: Iterable<BotView>): ProjectRecord[] {
  return [...bots]
    .filter((bot) => isPersonalBot(bot) && bot.folder)
    .map((bot) => ({ id: bot.project_id, name: bot.name, path: bot.folder!, created_at: '' }));
}

/** The bots of one sidebar tab. */
export function botsOfKind(
  botsByProject: ReadonlyMap<string, readonly BotView[]> | undefined,
  personal: boolean,
): Map<string, readonly BotView[]> {
  const result = new Map<string, readonly BotView[]>();
  for (const [projectId, bots] of botsByProject ?? []) {
    const kept = bots.filter((bot) => isPersonalBot(bot) === personal);
    if (kept.length > 0) result.set(projectId, kept);
  }
  return result;
}
