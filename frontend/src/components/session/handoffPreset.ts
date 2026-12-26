/**
 * What the handoff dialog preselects once the daemon has said which utility
 * model the chat uses. A model picked by hand is never replaced, and a Private
 * chat is never left on a model remembered from another chat.
 */
export function handoffPreset(
  answer: { section?: string | null; model?: string | null } | null | 'failed',
  { usable, picked, remembered }: { usable: (model: string) => boolean; picked: boolean; remembered: boolean },
): { section: 'general' | 'private' | 'unknown'; privateModel: string | null; select?: string | null } {
  if (answer === 'failed') {
    // It may be a Private chat, so nothing stays preselected.
    return { section: 'unknown', privateModel: null, ...(picked ? {} : { select: null }) };
  }
  const model = answer?.model && usable(answer.model) ? answer.model : null;
  if (answer?.section === 'private') {
    return { section: 'private', privateModel: model, ...(picked ? {} : { select: model }) };
  }
  return { section: 'general', privateModel: null, ...(picked || remembered || !model ? {} : { select: model }) };
}
