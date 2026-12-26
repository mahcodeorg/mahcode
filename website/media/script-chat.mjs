// What the demo model says in chats and workers. Each scene is picked by the
// last user message; its steps are taken one per model request.
import { MODEL } from './config.mjs';
import { personalChat } from './script-personal.mjs';
import { reviewerChat, reviewerWorkers } from './script-reviewer.mjs';
import { teamChat } from './script-team.mjs';
import { worldScenes, wakeScene } from './script-world.mjs';
import { BOTS } from './world-data.mjs';

const tool = (name, args) => ({ name, args });
const read = (path) => tool('read', { path });

const worker = (title, prompt) => (ctx) =>
  tool('mcp__local-mahcode__create_session', {
    parent_session_id: ctx.sessionId,
    hidden: false,
    title,
    model: MODEL,
    workspace: 'new',
    prompt,
  });

export const LINES = {
  heights: 'Heights in metres. Feet can be a setting.',
  release: 'We release every second Thursday. Next one is January 7.',
  harmonic: 'Do we support stations without a harmonic model?',
  cache: 'Cache the station list so the app opens offline.',
  widgets: 'Start a lock screen widget too, and dark mode for the chart.',
  clocks: 'Tide times for Lisbon are an hour off since the clocks changed.',
  rule: "Good. Show times in the station's timezone, never the phone's.",
  next: 'What is left before the next release?',
  moved: 'Move the next release to 14 January, the widget needs another week.',
  during: 'What are the two workers doing now?',
};

// Runs the real `formatTime`; it fails without the edit above it.
const TIMEZONE_TEST = `import test from 'node:test';
import assert from 'node:assert';
import { formatTime } from '../src/format.ts';

const station = { timeZone: 'Europe/Lisbon' };

test('keeps the station clock across the change', () => {
  assert.equal(formatTime({ station, at: '2026-10-24T12:00:00Z' }), '13:00');
  assert.equal(formatTime({ station, at: '2026-10-26T12:00:00Z' }), '12:00');
});
`;

const chat = [
  [LINES.heights, [
    { text: 'Checking how heights are printed now.', tools: [read('src/format.ts')] },
    { text: 'Metres is already the default in `formatHeight`, and feet is behind a flag. I will keep it that way and add the flag to Settings.' },
  ]],
  [LINES.release, [
    { text: 'OK. Releases go out every second Thursday, next on 7 January. I will have Release notes keep the changelog ready the day before.' },
  ]],
  [LINES.harmonic, [
    { text: 'Checking the station list.', tools: [read('src/stations.ts')] },
    { text: 'Not yet. Lisbon, Peniche and Hossegor all have one. I would leave it open until someone asks for a spot without it.' },
  ]],
  [LINES.cache, [
    { text: 'I will give this to a worker.', tools: [worker('Cache station list offline', 'Offline cache task: keep the station list on the device so the app opens without a network. Add src/cache.ts and a test.')] },
    { text: 'Started. It works in its own worktree and I will check it when it is done.' },
  ]],
  [LINES.widgets, [
    // One at a time: two `workspace: "new"` calls in one step can collide in git.
    { text: 'Two workers, one each.', tools: [worker('Widget for the lock screen', 'Lock screen task: show the next high and low water for the chosen station.')] },
    { tools: [worker('Dark mode for the chart', 'Dark chart task: give the tide chart colours that work on a dark background.')] },
    { text: 'Both are running, each in its own worktree.' },
  ]],
  [LINES.clocks, [
    { text: 'Looking at how times are formatted.', tools: [tool('grep', { pattern: 'DateTimeFormat|timeZone', path: 'src' })] },
    { text: "Found it. `formatTime` has no `timeZone`, so it uses the phone's. Each station already has one. Handing the fix to a worker.", tools: [
      worker('Fix tide times timezone', "Timezone task: formatTime in src/format.ts formats in the phone's timezone. Use the station's timeZone and add a test across the clock change."),
    ] },
    { text: 'A worker is on it. I will check the result when it finishes.' },
  ]],
  [LINES.rule, [
    { text: 'Agreed. That is now the rule for every time the app shows, including the widget.' },
  ]],
  [LINES.next, [
    { text: 'Before 7 January:\n\n- Merge the timezone fix and the offline cache\n- Finish the lock screen widget\n- Finish dark mode for the chart\n\nThe changelog is up to date so far.' },
  ]],
  [LINES.moved, [
    { text: 'OK. The next release is now Thursday 14 January.' },
  ]],
  [LINES.during, [
    // Little is left in context right after a compaction.
    { text: 'Both are still running: the lock screen widget and dark mode for the chart. I will check each one when it finishes.', promptTokens: 16_000 },
  ]],
  ['[worker "Fix tide times timezone"', [
    { text: "Fixed. Tide times now use the station's timezone, so Lisbon is right again after the clock change.\n\n- `src/format.ts` passes `event.station.timeZone`\n- New test for both sides of the change, all tests pass\n\nReady to merge when you are." },
  ]],
  ['[worker "Cache station list offline"', [
    { text: 'The offline cache is done. The station list is saved on the device and the app opens without a network. Tests pass.' },
  ]],
];

const workers = [
  ['Offline cache task', [
    { tools: [read('src/stations.ts')] },
    { tools: [tool('write', { path: 'src/cache.ts', content: "import { stations, type Station } from './stations';\n\nconst KEY = 'stations.v1';\n\nexport function cachedStations(storage: Storage): Station[] {\n  const saved = storage.getItem(KEY);\n  if (saved) return JSON.parse(saved);\n  storage.setItem(KEY, JSON.stringify(stations));\n  return stations;\n}\n" })] },
    { text: 'Added `src/cache.ts`. The station list now loads without a network.' },
  ]],
  ['Timezone task', [
    { tools: [read('src/format.ts')] },
    { tools: [tool('edit', { path: 'src/format.ts', old_string: "    minute: '2-digit',\n", new_string: "    minute: '2-digit',\n    timeZone: event.station.timeZone,\n" })] },
    { tools: [tool('write', { path: 'test/timezone.test.mjs', content: TIMEZONE_TEST })] },
    { tools: [tool('shell', { command: 'node --test', description: 'Run the tests' })] },
    { text: "`formatTime` now uses the station's timezone. Added a test across the clock change. All tests pass." },
  ]],
  ['Lock screen task', [
    { tools: [read('src/tides.ts')] },
    { text: 'Laying out the widget. '.repeat(400), slow: true },
  ]],
  ['Dark chart task', [
    { tools: [read('src/format.ts')] },
    { text: 'Picking chart colours. '.repeat(400), slow: true },
  ]],
];

/** How full the lead bot's context is at each of the user's messages. */
const CONTEXT = [14_000, 38_000, 61_000, 83_000, 104_000, 128_000, 146_000, 153_000, 158_000, 163_000];

export function chatTurn(system, messages) {
  const lead = system.includes('You are "Tidepool lead"');
  // Bots of the world keep their own context figure through later turns.
  const bot = BOTS.find((b) => system.includes(`You are "${b.name}"`));
  const sessionId = /Session id: ([0-9a-f-]{36})/.exec(system)?.[1];
  const table = [
    ...personalChat,
    ...worldScenes,
    ...(system.includes('Project Bot') ? [...chat, ...reviewerChat, ...teamChat, wakeScene] : [...workers, ...reviewerWorkers]),
  ];
  // The newest user message that starts a scene; later ones (steers, notes) do not.
  for (let at = messages.length - 1; at >= 0; at--) {
    if (messages[at].role !== 'user') continue;
    const found = table.find(([key]) => messages[at].text.includes(key));
    if (!found) continue;
    const done = messages.slice(at + 1).filter((m) => m.role === 'assistant').length;
    const step = found[1][done] ?? { text: 'OK.' };
    const turn = messages.filter((m) => m.role === 'user').length;
    return {
      content: step.text ?? '',
      tools: (step.tools ?? []).map((t) => (typeof t === 'function' ? t({ sessionId, messages }) : t)),
      promptTokens: step.promptTokens ?? (lead ? CONTEXT[Math.min(turn - 1, CONTEXT.length - 1)] + done * 900 : bot && bot.ctx * 1000 + done * 900),
      ...(step.slow ? { speed: 1 } : {}),
      ...(step.hold ? { hold: step.hold } : {}),
    };
  }
  return { content: 'OK.' };
}
