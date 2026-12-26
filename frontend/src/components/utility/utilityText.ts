// What is said about the utility models, shared by Settings, a bot's settings
// and first launch.

import type { UtilitySection } from '../../api/utilityModels';

export const UTILITY_INTRO =
  'A utility model is a second model that works in the background; your chat itself still goes to the chat’s own model.';

export const WHY_POINTS: readonly { lead: string; rest: string }[] = [
  { lead: 'Long chats keep going', rest: 'It shortens them.' },
  { lead: 'Your bot remembers', rest: 'It writes the bot’s notes.' },
  { lead: 'You pick up where you left off', rest: 'It writes the handoff to a fresh chat or another model.' },
];

export const WHY_CLOSE =
  'A weak model can lose or garble details, and your bot then works from those. A good one keeps what matters.';

/** The line under a section's name on its panel. */
export const TAGLINE: Record<UtilitySection, string> = {
  general: 'Everyday background work.',
  private: 'For sensitive text. Never uses General.',
};

/** What each section is good for, shown as chips. */
export const GOOD_FOR = {
  general: ['Coding', 'Public', 'Everyday'],
  private: ['Family', 'Health', 'Money', 'Client work'],
} as const satisfies Record<UtilitySection, readonly string[]>;

/** Which model to choose. */
export const CHOOSE: Record<UtilitySection, string> = {
  general: 'Free or cheap is fine, even if the provider keeps or learns from the text. Quality still matters.',
  private:
    'Pick a provider whose terms you trust, or a model on your own computer. mahcode can’t check what a provider does.',
};

/** What happens with no model. `standIn`: the default model that does General
 * work then, `null` for none, `undefined` where that isn't known. */
export function emptyText(section: UtilitySection, standIn?: string | null): string {
  if (section === 'private') {
    return 'Private work waits: no shortening and no notes until you choose.';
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
