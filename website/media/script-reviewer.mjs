// The Reviewer bot in harbor-api: four workers on four open issues. Each
// worker's last sentence is held until the shot releases it, so they finish on cue.
import { MODELS } from './world-data.mjs';

export const ASK = 'Work through the open issues.';

const tool = (name, args) => ({ name, args });
const read = (path) => tool('read', { path });
const edit = (path, old_string, new_string) => tool('edit', { path, old_string, new_string });
const run = tool('shell', { command: 'node --test', description: 'Run the tests' });

const worker = (title, prompt) => (ctx) =>
  tool('mcp__local-mahcode__create_session', {
    parent_session_id: ctx.sessionId,
    hidden: false,
    title,
    model: MODELS.sonnet,
    workspace: 'new',
    prompt,
  });

export const REPORTS = {
  health: 'The health check route is in. Three still running.',
  cache: 'Tide predictions are now cached for an hour.',
  station: 'Unknown stations now get a 404. Tests pass.',
};

export const reviewerChat = [
  // One worker per step: two new worktrees at once can collide in git.
  [ASK, [
    { text: 'Four open issues. One worker each.', tools: [worker('Add a health check', 'Issue 9: add a health check route.')] },
    { tools: [worker('Cache tide predictions', 'Issue 11: cache tide predictions for an hour.')] },
    { tools: [worker('Unknown station returns 404', 'Issue 12: an unknown station id returns an empty list. It should return 404.')] },
    { tools: [worker('Limit forecast to seven days', 'Issue 14: never return more than seven days of tides.')] },
    { text: 'All four are running.' },
  ]],
  ['[worker "Add a health check"', [{ text: REPORTS.health }]],
  ['[worker "Cache tide predictions"', [{ text: REPORTS.cache }]],
  ['[worker "Unknown station returns 404"', [{ text: REPORTS.station }]],
];

export const reviewerWorkers = [
  ['Issue 9:', [
    { tools: [read('src/server.ts')] },
    { tools: [edit('src/server.ts', "'/tides/:station'", "'/tides/:station', '/health'")] },
    { text: 'Added `/health`.', hold: 'health' },
  ]],
  ['Issue 11:', [
    { tools: [read('src/tides.ts')] },
    { tools: [tool('write', { path: 'src/cache.ts', content: "const HOUR = 3_600_000;\nconst saved = new Map<string, { at: number; value: unknown }>();\n\nexport function cached<T>(key: string, load: () => T, now = Date.now()): T {\n  const hit = saved.get(key);\n  if (hit && now - hit.at < HOUR) return hit.value as T;\n  const value = load();\n  saved.set(key, { at: now, value });\n  return value;\n}\n" })] },
    { tools: [run] },
    { text: 'Added a one hour cache. Tests pass.', hold: 'cache' },
  ]],
  ['Issue 12:', [
    { tools: [read('src/tides.ts')] },
    { tools: [edit('src/tides.ts', '  return { status: 200,', "  if (!stations.includes(station)) {\n    return { status: 404, body: { error: 'Unknown station' } };\n  }\n  return { status: 200,")] },
    { tools: [run] },
    { text: 'An unknown station now returns 404. All tests pass.', hold: 'station' },
  ]],
  ['Issue 14:', [
    { tools: [read('src/tides.ts')] },
    { text: 'Reading how the range is built.', hold: 'limit' },
  ]],
];
