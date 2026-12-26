// The personal bots shot, with the world's projects behind it: one bot plans dinners, then a second bot asks for a
// folder outside its own and the owner allows it.
import { api, tool, sessions } from './api.mjs';
import { launch, clickText } from './browser.mjs';
import { record, encode } from './capture.mjs';
import { pace } from './mock-model.mjs';
import { avatarIds } from './seed.mjs';
import { age, buildWorld } from './world.mjs';
import { MODELS } from './world-data.mjs';
import { ASKS, PLANNED, SOWN } from './script-personal.mjs';
import { DEMO_HOME, REPO, sleep } from './config.mjs';

const seen = (page, text) =>
  page.waitForFunction((text) => document.body.innerText.includes(text), { timeout: 30_000, polling: 50 }, text);

/** Name, folder, avatar, job, model, minutes since last used, what it was told. */
const BOTS = [
  ['Dinners', 'dinners', 'hamster', "Plans the week's meals", 'sonnet', 0, [ASKS.mondays, ASKS.soup]],
  ['Garden', 'garden', 'raccoon', 'Looks after the allotment notes', 'gemini', 3, [ASKS.tomatoes, ASKS.garlic]],
  ['Travel', 'travel', 'alpaca', 'Packing lists and trains', 'opus', 55, [ASKS.train]],
  ['Homework', 'homework', 'bumble', 'Helps with maths and spelling', 'gemini', 190, [ASKS.spelling]],
  ['Bills', 'bills', 'quokka', 'Due dates and receipts', 'codex', 1500, [ASKS.bills]],
  ['Running', 'running', 'deer-fawn', 'A plan for the next ten kilometres', 'sonnet', 0, [ASKS.run]],
  ['Birthdays', 'birthdays', 'sloth', 'Who, when and what to give', 'sonnet', 2900, [ASKS.birthday]],
  ['Books', 'books', 'highland-calf', 'What to read next', 'opus', 4400, [ASKS.book]],
  ['Repairs', 'repairs', 'copper-lantern', 'Jobs around the flat', 'codex', 8800, [ASKS.tap]],
];
/** Left unread, and left working. */
const UNREAD = 'Travel';
const WORKING = 'Running';

async function prepare() {
  await buildWorld();
  const ages = new Map();
  for (const [name, folder, icon, description, model, ago, history] of BOTS) {
    const reply = await api('POST', '/api/personal-bots', {
      name,
      description,
      icon: avatarIds(REPO)(icon),
      folder: `${DEMO_HOME}/mahcode-bots/${folder}`,
      model: MODELS[model],
      compactor_model: MODELS[model],
      auto_compact_tokens: 200_000,
      auto_compact_on_idle: false,
      context_enabled: false,
    });
    const bot = reply.bot ?? reply;
    // Wait for each answer, except from the one that is to be caught working.
    for (const line of history)
      await tool('send_message', { session_id: bot.session_id, content: line, wait: name !== WORKING });
    if (name === WORKING) continue;
    await sleep(500);
    if (name !== UNREAD) await api('POST', `/api/sessions/${bot.session_id}/read`);
    if (ago) ages.set(bot.session_id, ago);
  }
  age(ages);
}

export async function personalClip() {
  await prepare();
  // Just wide enough to dock the Bot Overview, with its large avatar, beside the chat.
  const { page, close } = await launch({ width: 1440, height: 900, scale: 2, sidebar: 300 });
  // Earlier shots hide the sidebar, and the daemon remembers it.
  await (await page.$('[aria-label="Show sidebar"]'))?.click();
  await sleep(600);
  await clickText(page, 'Personal', 'button,[role=tab]');
  // Read Garden's last reply now, so it has no "New reply" mark on camera.
  await clickText(page, 'Garden');
  await sleep(1500);
  await clickText(page, 'Dinners');
  await page.mouse.move(720, 8);
  await sleep(6000);
  const take = await record(page, 'personal');
  await sleep(400);
  const composer = await page.waitForSelector('textarea');
  await composer.click();
  pace.thinkMs = 850;
  pace.charsPerSecond = 110;
  await composer.type(ASKS.dinners, { delay: 12 });
  await sleep(250);
  await page.keyboard.press('Enter');
  await seen(page, PLANNED);
  // Happy, for long enough to be seen.
  await sleep(1300);
  await clickText(page, 'Garden');
  await sleep(600);
  const second = await page.waitForSelector('textarea');
  await second.click();
  pace.thinkMs = 300;
  await second.type(ASKS.sowing, { delay: 10 });
  await sleep(200);
  await page.keyboard.press('Enter');
  await seen(page, 'asks to use a folder');
  await seen(page, "so I've asked you for it.");
  await sleep(900);
  await clickText(page, 'Allow', 'button');
  await seen(page, SOWN);
  await sleep(1300);
  const seconds = encode('personal', await take.stop(), { width: 1920, height: 1200, crf: 25 });
  console.log(`personal ${seconds.toFixed(1)}s`);
  await close();
}
