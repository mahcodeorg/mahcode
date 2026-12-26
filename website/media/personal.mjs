// The personal bots shot: a 3D character plans dinners, then a second bot asks
// for a folder outside its own and the owner allows it.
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
  ['Dinners', 'dinners', '3d:haru', "Plans the week's meals", ASKS.mondays],
  ['Garden', 'garden', '3d:iro', 'Looks after the allotment notes', ASKS.garlic],
  ['Travel', 'travel', 'sea-turtle', 'Packing lists and trains'],
];

async function prepare() {
  // The status bar should not count the other shots' workers.
  for (const s of await sessions())
    if (s.status === 'running') await tool('stop_session', { session_id: s.id });
  for (const [name, folder, icon, description, history] of BOTS) {
    const reply = await api('POST', '/api/personal-bots', {
      name,
      description,
      icon: icon.startsWith('3d:') ? icon : avatarIds(REPO)(icon),
      folder: `${DEMO_HOME}/mahcode-bots/${folder}`,
      model: MODEL,
      compactor_model: MODEL,
      auto_compact_tokens: 200_000,
      auto_compact_on_idle: false,
      context_enabled: false,
    });
    if (history) await say(reply.bot ?? reply, history);
  }
}

/** The character stands at its large size; the app remembers that per bot. */
async function enlarge(page) {
  const live = '[data-testid="character-3d"][data-character-status="live"]';
  await page.waitForSelector(live, { timeout: 60_000 });
  await sleep(1200);
  await page.locator('[data-testid="character-3d-hit"]').hover();
  await page.locator('[aria-label="Large size"]').click();
  await page.mouse.move(760, 8);
  await sleep(2500);
}

export async function personalClip() {
  await prepare();
  const { page, close } = await launch({ width: 1512, height: 945, scale: 2, sidebar: 344, gpu: true });
  // Earlier shots hide the sidebar, and the daemon remembers it.
  await (await page.$('[aria-label="Show sidebar"]'))?.click();
  await sleep(600);
  await clickText(page, 'Personal', 'button,[role=tab]');
  // Visit both characters first, so neither is still loading on camera.
  await clickText(page, 'Garden');
  await enlarge(page);
  await clickText(page, 'Dinners');
  await enlarge(page);
  await sleep(6000);
  const take = await record(page, 'personal');
  await sleep(400);
  const composer = await page.waitForSelector('textarea');
  await composer.click();
  pace.thinkMs = 850;
  pace.charsPerSecond = 100;
  await composer.type(ASKS.dinners, { delay: 12 });
  await sleep(250);
  await page.keyboard.press('Enter');
  await seen(page, PLANNED);
  // Happy, for long enough to be seen.
  await sleep(1700);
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
  await sleep(1600);
  const seconds = encode('personal', await take.stop(), { width: 1920, height: 1200, crf: 25 });
  console.log(`personal ${seconds.toFixed(1)}s`);
  await close();
}
