// Redo all the footage: `npm run shoot`, or `node shoot.mjs hero phone` for
// some of it (the story before a shot is still played).
import { startModel, pace } from './mock-model.mjs';
import { writeHome, startDaemon, stopDaemon, portBusy } from './sandbox.mjs';
import { launch, clickText } from './browser.mjs';
import { record, encode, still } from './capture.mjs';
import { seed, settle, say } from './seed.mjs';
import { workersClip } from './reviewer.mjs';
import { personalClip } from './personal.mjs';
import { startAvatarServer } from './avatar-server.mjs';
import { api, until } from './api.mjs';
import { LINES } from './script-chat.mjs';
import { BASE, PORT, sleep } from './config.mjs';

const only = process.argv.slice(2);
const wanted = (name) => only.length === 0 || only.includes(name);
const seen = (page, text, timeout = 30_000) =>
  page.waitForFunction((text) => document.body.innerText.includes(text), { timeout, polling: 50 }, text);

/** Chat and Bot Overview only: the sidebar hidden, the icon rail and status bar cut off. */
const PANE = { width: 1152, height: 840 };
const PANE_CLIP = { crop: '2176:1632:128:0', width: 1440, height: 1080 };

async function openPane() {
  const browser = await launch({ ...PANE, scale: 2 });
  await clickText(browser.page, 'Tidepool lead');
  await sleep(800);
  // The daemon syncs this between clients, so a later shot finds it hidden already.
  const hide = await browser.page.$('[aria-label="Hide sidebar"]');
  await hide?.click();
  await browser.page.mouse.move(5, 500);
  await sleep(2000);
  return browser;
}

async function hero({ lead }) {
  // Wide enough for the app to dock the Bot Overview beside the chat.
  const { page, close } = await launch({ width: 1512, height: 945, scale: 2, sidebar: 344 });
  await clickText(page, 'Tidepool lead');
  await seen(page, 'Both are running');
  await sleep(2500);
  const composer = await page.waitForSelector('textarea');
  await composer.click();
  const take = await record(page, 'hero');
  pace.thinkMs = 650;
  await sleep(700);
  await composer.type(LINES.clocks, { delay: 32 });
  await sleep(350);
  await page.keyboard.press('Enter');
  await seen(page, 'Ready to merge when you are.', 60_000);
  await sleep(2600);
  const seconds = encode('hero', await take.stop(), { width: 1920, height: 1200, crf: 23 });
  console.log(`hero ${seconds.toFixed(1)}s`);
  await settle(lead.session_id);
  await close();
}

async function phone({ lead }) {
  const { page, close } = await launch({ width: 390, height: 844, scale: 3, mobile: true });
  await page.goto(`${BASE}/#/s/${lead.session_id}`);
  await seen(page, 'Ready to merge when you are.');
  await sleep(2500);
  await still(page, 'phone', 86);
  await close();
}

async function facts() {
  const { page, close } = await openPane();
  pace.contextMs = 1300;
  const take = await record(page, 'facts');
  await sleep(500);
  await page.locator('[aria-label="Open Bot Context"]').click();
  await sleep(900);
  await clickText(page, 'Update now', 'button');
  await sleep(350);
  await page.locator('[aria-label="Close"]').click();
  await seen(page, 'Bot Context updated');
  await sleep(600);
  await page.locator('[aria-label="Open Bot Context"]').click();
  await seen(page, "never the phone's.");
  await sleep(2200);
  await clickText(page, 'History', 'button,[role=tab]');
  await seen(page, 'Updated');
  await sleep(1200);
  // The changed fact: open it for its before, after and the words behind it.
  const entry = await page.waitForFunction(() =>
    [...document.querySelectorAll('li[data-change-id]')].find((el) => el.textContent.includes('Updated')),
  );
  await (await entry.asElement().$('button[aria-expanded]')).click();
  await sleep(3600);
  const seconds = encode('facts', await take.stop(), PANE_CLIP);
  console.log(`facts ${seconds.toFixed(1)}s`);
  await page.locator('[aria-label="Close"]').click();
  await close();
}

async function compact() {
  const { page, close } = await openPane();
  const composer = await page.waitForSelector('textarea');
  pace.summaryCharsPerSecond = 120;
  pace.thinkMs = 700;
  pace.charsPerSecond = 90;
  const take = await record(page, 'compact');
  await sleep(700);
  await clickText(page, 'Compact now', 'button');
  await seen(page, 'Writing the summary');
  await sleep(700);
  await composer.click();
  await composer.type(LINES.during, { delay: 34 });
  await sleep(300);
  await page.keyboard.press('Enter');
  await seen(page, 'Sending after compaction');
  await seen(page, 'I will check each one when it finishes.', 60_000);
  await sleep(2600);
  const seconds = encode('compact', await take.stop(), PANE_CLIP);
  console.log(`compact ${seconds.toFixed(1)}s`);
  await close();
}

if (await portBusy(PORT)) throw new Error(`port ${PORT} is in use`);
writeHome();
const model = await startModel();
const avatars = await startAvatarServer();
const daemon = await startDaemon();
try {
  const world = await seed();
  // The story runs in this order; each shot builds on the chat before it.
  if (wanted('hero')) await hero(world);
  else {
    await say(world.lead, LINES.clocks);
    // The bot is woken once the worker is done; the later shots show that report.
    await until('the worker report', async () =>
      JSON.stringify(await api('GET', `/api/sessions/${world.lead.session_id}/messages`)).includes('Ready to merge when you are.'),
    );
    await settle(world.lead.session_id);
  }
  if (wanted('phone')) await phone(world);
  await say(world.lead, LINES.rule);
  await say(world.lead, LINES.next);
  await say(world.lead, LINES.moved);
  if (wanted('facts')) await facts();
  if (wanted('compact')) await compact();
  // Last: it adds a bot, which the other shots must not have in their sidebar.
  if (wanted('workers')) await workersClip();
  // After the others: the personal bots would show in their tabs.
  if (wanted('personal')) await personalClip();
} finally {
  await stopDaemon(daemon);
  model.close();
  avatars.close();
  avatars.closeAllConnections();
  model.closeAllConnections();
  console.log((await portBusy(PORT)) ? `port ${PORT} still busy` : `port ${PORT} is free`);
}
process.exit(0);
