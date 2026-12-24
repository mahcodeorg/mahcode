// The owl shot: workers finish one by one, the bot wakes and reports, then one
// worker's session is opened.
import { api, tool, until, sessions } from './api.mjs';
import { launch, clickText } from './browser.mjs';
import { record, encode } from './capture.mjs';
import { pace, release, holding } from './mock-model.mjs';
import { createBot } from './seed.mjs';
import { ASK, REPORTS } from './script-reviewer.mjs';
import { BASE, sleep } from './config.mjs';

const seen = (page, text) =>
  page.waitForFunction((text) => document.body.innerText.includes(text), { timeout: 30_000, polling: 50 }, text);

const bySession = async (id) => (await sessions()).find((s) => s.id === id);

/** A new bot with its four workers started and waiting to be released. */
async function prepare() {
  // Only harbor-api work should count in the status bar.
  for (const s of await sessions())
    if (s.status === 'running') await tool('stop_session', { session_id: s.id });
  const projects = await api('GET', '/api/projects');
  const harbor = (projects.projects ?? projects).find((p) => p.name === 'harbor-api');
  const bot = await createBot(harbor.id, 'Reviewer', 'snow-owl', 'Works through open issues');
  await tool('send_message', { session_id: bot.session_id, content: ASK, wait: false });
  await until('four held workers', async () => holding().length === 4, 60_000);
  await until('an idle reviewer', async () => (await bySession(bot.session_id)).status !== 'running');
  return bot;
}

/** Show the harbor-api worktrees, with the other project folded away. */
async function arrangeSidebar(page) {
  const show = await page.$('[aria-label="Show sidebar"]');
  await show?.click();
  await sleep(600);
  const shown = (text) => page.evaluate((text) => document.body.innerText.includes(text), text);
  if (await shown('Tidepool lead')) await clickText(page, 'tidepool', 'span,div,button');
  await sleep(400);
  if (!(await shown('unknown-station'))) await clickText(page, 'harbor-api', 'span,div,button');
  await sleep(400);
}

export async function workersClip() {
  const bot = await prepare();
  // The same window as the hero: the overview docks only beside a wide column.
  const { page, close } = await launch({ width: 1512, height: 945, scale: 2, sidebar: 344 });
  await page.goto(`${BASE}/#/s/${bot.session_id}`);
  await seen(page, 'All four are running.');
  await arrangeSidebar(page);
  await page.mouse.move(760, 8);
  await sleep(2000);

  // Start while the bot is replying: waiting on workers, it half closes its eyes.
  pace.thinkMs = 300;
  pace.charsPerSecond = 32;
  release('health');
  await seen(page, 'The health check');
  const take = await record(page, 'workers');
  await seen(page, REPORTS.health);
  await sleep(1300);
  pace.charsPerSecond = 55;
  release('cache');
  await seen(page, REPORTS.cache);
  await sleep(1300);
  release('station');
  await seen(page, REPORTS.station);
  await sleep(1500);
  await clickText(page, 'Unknown station returns 404', '[aria-label="Managed session list"] button');
  await seen(page, 'Worked');
  await sleep(350);
  const header = await page.waitForSelector('[data-testid="turn-header"]');
  await header.click();
  await sleep(350);
  await clickText(page, 'node --test', 'span,code');
  await page.mouse.move(760, 8);
  await sleep(3200);
  const seconds = encode('workers', await take.stop(), { width: 1920, height: 1200, crf: 23 });
  console.log(`workers ${seconds.toFixed(1)}s`);
  release('limit');
  await close();
}
