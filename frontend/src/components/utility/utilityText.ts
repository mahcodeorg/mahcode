// What is said about the utility models, shared by Settings, a bot's settings
// and first launch.

import type { UtilitySection } from '../../api/utilityModels';

export const UTILITY_INTRO =
  'A utility model is a second model that works in the background; your chat itself still goes to the chat’s own model.';

export const WHY_POINTS: readonly { lead: string; rest: string }[] = [
  { lead: 'Long chats keep going', rest: 'it shortens them.' },
  { lead: 'Your bot remembers', rest: 'it writes the bot’s notes.' },
  { lead: 'You can pick up where you left off', rest: 'it writes the handoff to a fresh chat or another model.' },
];

export const WHY_CLOSE =
  'A weak model can lose or garble details, and your bot then works from those. A good one keeps what matters.';

/** The lines of a section's panel, in the order both are read. */
export const SECTION_FACTS: Record<UtilitySection, { what: string; pickFor: string; choose: string }> = {
  general: {
    what: 'The helper for everyday background work.',
    pickFor: 'Coding projects, public or everyday things.',
    choose:
      'Free or cheap is fine for privacy: here it doesn’t matter if the provider keeps or learns from the text. Quality still matters.',
  },
  private: {
    what: 'The helper for text that should not be recorded or used for training.',
    pickFor: 'Family, health, money, client work.',
    choose:
      'A provider whose terms you trust, or a model on your own computer. mahcode can’t check what a provider does. Quality still matters.',
  },
};

export const FACT_LABELS = { what: 'What it is', pickFor: 'Pick it for', choose: 'Which model', empty: 'Left empty' };

/** What happens with no model. `standIn`: the default model that does General
 * work then, `null` for none, `undefined` where that isn't known. */
export function emptyText(section: UtilitySection, standIn?: string | null): string {
  if (section === 'private') {
    return 'Private work waits: long chats aren’t shortened and no notes are written. It never goes to the General model.';
  }
  if (standIn) return `Your default model ${standIn} does this work.`;
  const waits = 'long chats of General bots aren’t shortened and they keep no notes';
  return standIn === null
    ? `Until you choose, ${waits}.`
    : `Your default model does this work, if you chose one. Otherwise ${waits}.`;
}

/** The one line on a bot's General or Private card. */
export const CARD_TEXT: Record<UtilitySection, string> = {
  general: 'Everyday work. Fine if the provider keeps the text.',
  private: 'Text you don’t want recorded or trained on. Never uses General.',
};
