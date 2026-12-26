// What the demo model says while the world is being built.
import { BOTS, BUSY, SESSIONS, WEBSITE_WORKERS, MODELS } from './world-data.mjs';

export const WEBSITE_ASK = 'Fix the menu on phones and add opening hours.';
export const workerPrompt = (title) => `Task: ${title}.`;
export const sessionPrompt = (title) => `Please look into this: ${title}`;

/** One real step, so the row has a context figure, then the turn that stays open. */
const busy = (thousands) => [
  { tools: [{ name: 'read', args: { path: 'README.md' } }], promptTokens: thousands * 1000 },
  { hold: BUSY },
];

/** A bot turn that starts its workers, one per step, then says `done`. */
const starts = (workers, model, done) => [
  ...workers.map(([title]) => ({
    tools: [
      ({ sessionId }) => ({
        name: 'mcp__local-mahcode__create_session',
        args: { parent_session_id: sessionId, hidden: false, title, model, prompt: workerPrompt(title) },
      }),
    ],
  })),
  { text: done },
];

const workerScenes = [...BOTS.flatMap((bot) => bot.workers ?? []), ...WEBSITE_WORKERS].map(([title, open], i) => [
  workerPrompt(title),
  open ? busy(31 + i * 7) : [{ text: 'Done, and the tests pass.', promptTokens: (14 + i * 9) * 1000 }],
]);

export const worldScenes = [
  ...BOTS.filter((bot) => bot.say).map((bot) => [
    bot.say[0],
    bot.workers
      ? starts(bot.workers, MODELS[bot.model], bot.say[1]).map((step) => ({ ...step, promptTokens: bot.ctx * 1000 }))
      : [{ text: bot.say[1], promptTokens: bot.ctx * 1000 }],
  ]),
  ...BOTS.filter((bot) => bot.busy).map((bot) => [bot.busy, busy(bot.ctx)]),
  [WEBSITE_ASK, starts(WEBSITE_WORKERS, MODELS.sonnet, 'Two workers are on it.')],
  ...SESSIONS.map(([title, , , ctx, ago]) => [
    sessionPrompt(title),
    ago === BUSY ? busy(ctx) : [{ text: 'Had a look. The change is ready for you.', promptTokens: ctx * 1000 }],
  ]),
  ...workerScenes,
];

/** Last resort for a finished worker's report, after the shots' own scenes. */
export const wakeScene = ['[worker "', [{ text: 'Checked it. It is good to merge.', promptTokens: 36_000 }]];
