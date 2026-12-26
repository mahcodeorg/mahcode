// The team shot: a task for the website bot, which looks up the other bots,
// asks the backend one and carries on with its answer.
import { api, until } from './api.mjs';
import { launch } from './browser.mjs';
import { record, encode } from './capture.mjs';
import { pace, release, holding } from './mock-model.mjs';
import { createBot, say, settle } from './seed.mjs';
import { ASK, ASKED, EARLIER, FINISHED, TOLD } from './script-team.mjs';
import { BASE, DEMO_HOME, sleep } from './config.mjs';

const seen = (page, text) =>
  page.waitForFunction((text) => document.body.innerText.includes(text), { timeout: 30_000, polling: 50 }, text);

const BOTS = [
  ['surf-site', 'Website', 'arctic-fox', 'Builds the public site'],
  ['harbor-api', 'Backend', 'mint-cube', 'Owns the API and the station data'],
  ['surf-site', 'Newsletter', 'otter', 'Writes the monthly email'],
  ['surf-site', 'Design', 'red-panda', 'Keeps colours and layout consistent'],
];

async function prepare() {
  const projects = {};
  for (const name of ['surf-site', 'harbor-api'])
    projects[name] = await api('POST', '/api/projects', { name, path: `${DEMO_HOME}/${name}` });
  const bots = {};
  for (const [project, name, slug, description] of BOTS)
    bots[name] = await createBot(projects[project].id, name, slug, description);
  await say(bots.Backend, EARLIER.backend);
  await say(bots.Design, EARLIER.design);
  await settle(bots.Website.session_id);
  return bots;
}

/** Wait, on camera, until the model is holding the reply called `name`. */
const held = (name) => until(`the ${name} reply`, async () => holding().includes(name));

/** Unfold the newest message from another bot, to show what it says. */
async function openMessage(page, prefix, from = '') {
  const row = await page.waitForFunction(
    (prefix, from) =>
      [...document.querySelectorAll('[data-testid="origin-message-row"]')]
        .findLast((el) => el.textContent.startsWith(prefix) && el.textContent.includes(from)),
    { timeout: 30_000, polling: 50 },
    prefix,
    from,
  );
  await sleep(500);
  await (await row.asElement().$('button[aria-expanded]')).click();
}

/** Pick a bot in the sidebar; its name also turns up in the chat. */
async function openBot(page, name) {
  const found = await page.waitForFunction(
    (name) =>
      [...document.querySelectorAll('span,div')].find(
        (el) => el.textContent.trim() === name && el.getClientRects()[0]?.right < 300,
      ),
    { timeout: 10_000 },
    name,
  );
  await found.asElement().click();
}

/** `narrow` films the same story in the app's phone-width layout, for phones. */
export async function teamClip({ narrow = false } = {}) {
  Object.assign(pace, { thinkMs: 500, charsPerSecond: 260 });
  const bots = await prepare();
  const { page, close } = await launch(
    narrow ? { width: 500, height: 625, scale: 2 } : { width: 1440, height: 900, scale: 2, sidebar: 300 },
  );
  // The narrow layout has no sidebar beside the chat: go to the chat itself.
  const open = async (name) =>
    narrow ? page.goto(`${BASE}/#/s/${bots[name].session_id}`) : openBot(page, name);
  // Read the other chats now, so they have no "New reply" mark on camera.
  for (const name of ['Design', 'Backend', 'Website']) {
    await open(name);
    await sleep(1200);
  }
  await page.mouse.move(720, 8);
  await sleep(5000);
  const composer = await page.waitForSelector('textarea');
  await composer.click();
  const take = await record(page, 'team');
  pace.thinkMs = 700;
  pace.charsPerSecond = 80;
  await sleep(500);
  await composer.type(ASK, { delay: 24 });
  await sleep(300);
  await page.keyboard.press('Enter');
  await seen(page, ASKED);
  await held('backend');
  await sleep(1600);
  await open('Backend');
  await openMessage(page, 'Task from');
  await sleep(1700);
  release('backend');
  await seen(page, TOLD);
  await held('website');
  await sleep(1500);
  await open('Website');
  await openMessage(page, 'Message from', 'Backend');
  await sleep(1700);
  release('website');
  await seen(page, FINISHED);
  await page.mouse.move(720, 8);
  await sleep(3200);
  const name = narrow ? 'team-narrow' : 'team';
  const size = narrow ? { width: 800, height: 1000 } : { width: 1920, height: 1200 };
  // The poster is the end of the story, not the empty chat it starts from.
  const seconds = encode(name, await take.stop(), { ...size, crf: 24, posterFromEnd: 1.5 });
  console.log(`${name} ${seconds.toFixed(1)}s`);
  await close();
}
