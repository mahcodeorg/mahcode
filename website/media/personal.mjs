// The personal bots shot: one bot plans dinners, then a second bot asks for a
// folder outside its own and the owner allows it.
import { api, tool, sessions } from './api.mjs';
import { launch, clickText } from './browser.mjs';
import { record, encode } from './capture.mjs';
import { pace } from './mock-model.mjs';
import { avatarIds, say } from './seed.mjs';
import { ASKS, PLANNED, SOWN } from './script-personal.mjs';
import { DEMO_HOME, MODEL, REPO, sleep } from './config.mjs';

const seen = (page, text) =>
  page.waitForFunction((text) => document.body.innerText.includes(text), { timeout: 30_000, polling: 50 }, text);

const BOTS = [
  ['Dinners', 'dinners', 'hamster', "Plans the week's meals", [ASKS.mondays, ASKS.soup]],
  ['Garden', 'garden', 'hedgehog', 'Looks after the allotment notes', [ASKS.tomatoes, ASKS.garlic]],
  ['Travel', 'travel', 'penguin', 'Packing lists and trains', []],
];

async function prepare() {
  // The status bar should not count the other shots' workers.
  for (const s of await sessions())
    if (s.status === 'running') await tool('stop_session', { session_id: s.id });
  for (const [name, folder, icon, description, history] of BOTS) {
    const reply = await api('POST', '/api/personal-bots', {
      name,
      description,
      icon: avatarIds(REPO)(icon),
      folder: `${DEMO_HOME}/mahcode-bots/${folder}`,
      model: MODEL,
      compactor_model: MODEL,
      auto_compact_tokens: 200_000,
      auto_compact_on_idle: false,
      context_enabled: false,
    });
    for (const line of history) await say(reply.bot ?? reply, line);
  }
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
