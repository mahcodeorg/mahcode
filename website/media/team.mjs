// The team shot: a task for the website bot, which looks up the other bots,
// asks the backend one and carries on with its answer.
import { until } from './api.mjs';
import { launch, clickText } from './browser.mjs';
import { record, encode } from './capture.mjs';
import { pace, release, holding } from './mock-model.mjs';
import { buildWorld } from './world.mjs';
import { ASK, ASKED, FINISHED, TOLD } from './script-team.mjs';
import { BASE, sleep } from './config.mjs';

const seen = (page, text) =>
  page.waitForFunction((text) => document.body.innerText.includes(text), { timeout: 30_000, polling: 50 }, text);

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

/** Scroll the list of bots to its end and back, so all of them are seen. */
async function tour(page) {
  const scroll = (to) =>
    page.evaluate(
      async (to) => {
        let list = document.querySelector('[data-testid="bots-sidebar-list"]');
        while (list && !(list.scrollHeight > list.clientHeight + 4 && /auto|scroll/.test(getComputedStyle(list).overflowY)))
          list = list.parentElement;
        const from = list.scrollTop;
        const end = to * (list.scrollHeight - list.clientHeight);
        const start = performance.now();
        await new Promise((done) => {
          const step = (now) => {
            const t = Math.min(1, (now - start) / 1100);
            list.scrollTop = from + (end - from) * (0.5 - Math.cos(Math.PI * t) / 2);
            if (t < 1) requestAnimationFrame(step);
            else done();
          };
          requestAnimationFrame(step);
        });
      },
      to,
    );
  await scroll(1);
  await sleep(350);
  await scroll(0);
}

/** `narrow` films the same story in the app's phone-width layout, for phones. */
export async function teamClip({ narrow = false } = {}) {
  Object.assign(pace, { thinkMs: 500, charsPerSecond: 260 });
  const { bots } = await buildWorld();
  const { page, close } = await launch(
    narrow ? { width: 500, height: 625, scale: 2 } : { width: 1512, height: 945, scale: 2, sidebar: 330 },
  );
  const row = (name) => `[data-testid="bots-sidebar-list"] [data-bot-session-id="${bots[name].session_id}"]`;
  // On a phone the list is a drawer over the chat; picking a bot closes it.
  const showList = async () => {
    if (!narrow) return;
    await page.locator('[aria-label="Open menu"]').click();
    await page.waitForSelector('[data-testid="bots-sidebar-list"]', { visible: true });
    await sleep(700);
  };
  const open = async (name) => {
    await showList();
    await page.locator(row(name)).click();
  };
  // Start on the website bot's chat, with the sidebar on its Bots tab.
  await page.goto(`${BASE}/#/s/${bots.Website.session_id}`);
  await sleep(1500);
  if (narrow) {
    await page.locator('[aria-label="Open menu"]').click();
    await sleep(900);
  }
  await clickText(page, 'Bots', '[role=tab]');
  await page.waitForSelector(row('Website'), { visible: true });
  if (!narrow) await page.mouse.move(720, 8);
  await sleep(4000);
  const take = await record(page, 'team');
  pace.thinkMs = 450;
  pace.charsPerSecond = 130;
  await sleep(500);
  await tour(page);
  await sleep(200);
  if (narrow) {
    await page.locator(row('Website')).click();
    await sleep(500);
  }
  const composer = await page.waitForSelector('textarea');
  await composer.click();
  await composer.type(ASK, { delay: 12 });
  await sleep(300);
  await page.keyboard.press('Enter');
  await seen(page, ASKED);
  await held('backend');
  await sleep(700);
  await open('Backend');
  await openMessage(page, 'Task from');
  await sleep(1100);
  release('backend');
  await seen(page, TOLD);
  await held('website');
  await sleep(600);
  await open('Website');
  await openMessage(page, 'Message from', 'Backend');
  await sleep(1100);
  release('website');
  await seen(page, FINISHED);
  await page.mouse.move(720, 8);
  await sleep(2200);
  const name = narrow ? 'team-narrow' : 'team';
  const size = narrow ? { width: 800, height: 1000 } : { width: 1920, height: 1200 };
  // The poster is the end of the story, not the empty chat it starts from.
  const seconds = encode(name, await take.stop(), { ...size, crf: 28, posterFromEnd: 1.5 });
  console.log(`${name} ${seconds.toFixed(1)}s`);
  await close();
}
