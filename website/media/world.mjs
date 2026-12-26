// Fills a fresh sandbox with projects, bots, sessions and schedules through the
// daemon's own API, then moves the timestamps back so they were not all made now.
import path from 'node:path';
import { DatabaseSync } from 'node:sqlite';
import { api, tool, until, sessions } from './api.mjs';
import { DEMO_HOME, REPO, WORK, sleep } from './config.mjs';
import { avatarIds } from './seed.mjs';
import { EARLIER } from './script-team.mjs';
import { WEBSITE_ASK, sessionPrompt } from './script-world.mjs';
import { BOTS, BUSY, MODELS, PROJECTS, SESSIONS } from './world-data.mjs';

const send = (bot, content) => tool('send_message', { session_id: bot.session_id, content, wait: false });
const running = async () => (await sessions()).filter((s) => s.status === 'running');

/** Wait until only the turns that are meant to go on are running. */
export async function quiet(busy) {
  await sleep(700);
  for (let still = 0; still < 4; ) {
    const extra = (await running()).filter((s) => !busy.has(s.title));
    still = extra.length ? 0 : still + 1;
    await sleep(300);
  }
}

/** Titles of the sessions and bots that keep working. */
const busyTitles = () =>
  new Set([
    ...BOTS.filter((bot) => bot.busy).map((bot) => bot.name),
    ...BOTS.flatMap((bot) => bot.workers ?? []).filter(([, busy]) => busy).map(([title]) => title),
    ...SESSIONS.filter((s) => s[4] === BUSY).map(([title]) => title),
  ]);

/** Shift everything a session holds into the past, by session id. */
export function age(minutesBySession) {
  const db = new DatabaseSync(path.join(WORK, 'demo-home/.local/share/mahcode/mahcode.db'), { timeout: 5000 });
  const tables = ['sessions', 'messages'];
  // Ids are stored as 16 bytes, timestamps mostly as microseconds.
  const blob = (id) => Buffer.from(id.replaceAll('-', ''), 'hex');
  for (const table of tables) {
    const columns = db.prepare(`PRAGMA table_info(${table})`).all().map((c) => c.name);
    const key = table === 'sessions' ? 'id' : 'session_id';
    for (const column of columns.filter((c) => /_at$/.test(c))) {
      for (const [id, minutes] of minutesBySession) {
        const row = db.prepare(`SELECT ${column} AS v, typeof(${column}) AS t FROM ${table} WHERE ${key} = ? AND ${column} IS NOT NULL LIMIT 1`).get(blob(id));
        if (!row) continue;
        if (row.t === 'integer') {
          // Seconds, milliseconds or microseconds, told apart by size.
          const perMinute = row.v > 1e14 ? 6e7 : row.v > 1e11 ? 6e4 : 60;
          db.prepare(`UPDATE ${table} SET ${column} = ${column} - ? WHERE ${key} = ?`).run(minutes * perMinute, blob(id));
        } else {
          db.prepare(`UPDATE ${table} SET ${column} = strftime('%Y-%m-%dT%H:%M:%fZ', ${column}, ?) WHERE ${key} = ?`).run(`-${minutes} minutes`, blob(id));
        }
      }
    }
  }
  db.close();
}

export async function buildWorld() {
  const projects = {};
  for (const name of PROJECTS)
    projects[name] = await api('POST', '/api/projects', { name, path: `${DEMO_HOME}/${name}` });

  const icon = avatarIds(REPO);
  const bots = {};
  for (const { project, name, icon: slug, model, job } of BOTS) {
    bots[name] = await api('POST', `/api/projects/${projects[project].id}/bots`, {
      name,
      description: job,
      icon: icon(slug),
      model: MODELS[model],
      compactor_model: MODELS[model],
      auto_compact_tokens: 200_000,
      auto_compact_on_idle: false,
      context_enabled: false,
    });
  }
  for (const bot of BOTS.filter((b) => b.daily))
    await api('POST', '/api/automations', {
      name: bot.daily,
      target_bot_id: bots[bot.name].id,
      project_id: projects[bot.project].id,
      prompt: bot.daily,
      schedule: { type: 'cron', expr: '0 8 * * *' },
    });

  const busy = busyTitles();
  for (const [title, project, model] of SESSIONS) {
    await tool('create_session', {
      directory: `${DEMO_HOME}/${project}`,
      title,
      model: MODELS[model],
      prompt: sessionPrompt(title),
    });
  }
  await quiet(busy);
  for (const bot of BOTS.filter((b) => b.say)) await send(bots[bot.name], bot.say[0]);
  await quiet(busy);
  // The website and backend bots have a past of their own, shown in the clips.
  await send(bots.Website, WEBSITE_ASK);
  await quiet(busy);
  await send(bots.Backend, EARLIER.backend);
  await send(bots.Design, EARLIER.design);
  await quiet(busy);
  for (const bot of BOTS.filter((b) => b.busy)) await send(bots[bot.name], bot.busy);
  await until('every busy turn', async () => (await running()).length === busy.size);

  const all = await sessions();
  const unread = new Set([
    ...BOTS.filter((b) => b.unread).map((b) => b.name),
    ...SESSIONS.filter((s) => s[4] === 'unread').map(([title]) => title),
  ]);
  for (const s of all)
    if (s.status !== 'running' && !unread.has(s.title)) await api('POST', `/api/sessions/${s.id}/read`);

  const ages = new Map();
  for (const bot of BOTS) if (bot.ago && !bot.busy) ages.set(bots[bot.name].session_id, bot.ago);
  for (const [title, , , , ago] of SESSIONS)
    if (typeof ago === 'number') ages.set(all.find((s) => s.title === title).id, ago);
  // A worker is as old as the bot that started it.
  for (const s of all) {
    const owner = ages.get(s.owner_session_id ?? s.parent_session_id);
    if (owner && s.status !== 'running' && !ages.has(s.id)) ages.set(s.id, owner + 3);
  }
  age(ages);
  return { projects, bots, busy };
}
