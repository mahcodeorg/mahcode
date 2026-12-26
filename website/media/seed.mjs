// Projects, bots, a schedule and the lead bot's past conversation.
import fs from 'node:fs';
import { api, tool, until, sessions } from './api.mjs';
import { DEMO_HOME, MODEL, REPO, sleep } from './config.mjs';
import { LINES } from './script-chat.mjs';

const BOTS = [
  ['tidepool', 'Tidepool lead', 'arctic-fox', 'Plans the work and checks it'],
  ['tidepool', 'Bug triage', 'red-panda', 'Sorts new reports every morning'],
  ['tidepool', 'Release notes', 'otter', 'Writes the changelog'],
  ['tidepool', 'Docs', 'panda-pod', 'Keeps the docs current'],
  ['harbor-api', 'Backend', 'mint-cube', 'Station data and predictions'],
];
export function avatarIds(repo) {
  const source = fs.readFileSync(`${repo}/frontend/src/components/bots/botAnimatedAvatars.ts`, 'utf8');
  const slugs = [...source.matchAll(/\{ slug: '([a-z0-9-]+)'/g)].map((m) => m[1]);
  return (slug) => `avatar:${200 + slugs.indexOf(slug)}`;
}

/** Wait until the bot and every worker that is not meant to keep running are idle. */
export async function settle(botSession) {
  await sleep(600);
  for (let quiet = 0; quiet < 3; ) {
    const busy = (await sessions()).filter(
      (s) => s.status === 'running' && !/lock screen|Dark mode/.test(s.title ?? ''),
    );
    quiet = busy.length ? 0 : quiet + 1;
    if (quiet < 3) await sleep(400);
  }
}

export async function say(bot, content) {
  await tool('send_message', { session_id: bot.session_id, content, wait: true });
  await settle(bot.session_id);
}

export async function updateContext(bot) {
  await api('POST', `/api/bots/${bot.id}/context/update`);
  await until('context update', async () => !(await api('GET', `/api/bots/${bot.id}/context`)).updating);
}

export function createBot(projectId, name, slug, description) {
  return api('POST', `/api/projects/${projectId}/bots`, {
    name,
    description,
    icon: avatarIds(REPO)(slug),
    model: MODEL,
    compactor_model: MODEL,
    auto_compact_tokens: 200_000,
    auto_compact_on_idle: false,
    context_enabled: name === 'Tidepool lead',
  });
}

export async function seed() {
  const projects = {};
  for (const name of ['tidepool', 'harbor-api'])
    projects[name] = await api('POST', '/api/projects', { name, path: `${DEMO_HOME}/${name}` });

  const bots = {};
  for (const [project, name, slug, description] of BOTS) {
    bots[name] = await createBot(projects[project].id, name, slug, description);
  }
  await api('POST', '/api/automations', {
    name: 'Morning reports',
    target_bot_id: bots['Bug triage'].id,
    project_id: projects.tidepool.id,
    prompt: 'Sort the new reports.',
    schedule: { type: 'cron', expr: '0 8 * * *' },
  });

  const lead = bots['Tidepool lead'];
  await say(lead, LINES.heights);
  await say(lead, LINES.release);
  await say(lead, LINES.harmonic);
  await say(lead, LINES.cache);
  await updateContext(lead);
  await say(lead, LINES.widgets);
  const titles = (await sessions()).map((s) => s.title);
  for (const title of ['Cache station list offline', 'Widget for the lock screen', 'Dark mode for the chart'])
    if (!titles.includes(title)) throw new Error(`worker "${title}" did not start`);
  return { bots, lead };
}
