import fs from 'node:fs';
import path from 'node:path';
import puppeteer from 'puppeteer-core';
import { BASE, CHROME, WORK } from './config.mjs';

/** Height headless Chrome keeps for its own window frame. */
const WINDOW_CHROME = 87;

export async function launch({ width, height, scale, mobile = false, sidebar, gpu = false }) {
  const profile = fs.mkdtempSync(path.join(WORK, 'chrome-'));
  const browser = await puppeteer.launch({
    executablePath: CHROME,
    headless: true,
    userDataDir: profile,
    env: { PATH: '/usr/bin', HOME: profile, TZ: 'Europe/Lisbon', LANG: 'en_GB.UTF-8' },
    args: [
      '--lang=en-GB', '--force-color-profile=srgb', '--hide-scrollbars', '--font-render-hinting=none',
      // Headless Chrome has no WebGL unless told to use the graphics card.
      ...(gpu ? ['--use-angle=gl-egl', '--enable-gpu', '--ignore-gpu-blocklist'] : []),
      // Screencast frames are only full size when the scale is set here, not by emulation.
      ...(mobile ? [] : [`--force-device-scale-factor=${scale}`, `--window-size=${width},${height + WINDOW_CHROME}`]),
    ],
    defaultViewport: mobile ? { width, height, deviceScaleFactor: scale, isMobile: true, hasTouch: true } : null,
  });
  const page = await browser.newPage();
  await page.emulateMediaFeatures([{ name: 'prefers-color-scheme', value: 'dark' }]);
  await page.goto(BASE, { waitUntil: 'networkidle2' });
  await connect(page);
  if (sidebar) {
    // The same thing a person sets by dragging the sidebar edge.
    await page.evaluate((w) => localStorage.setItem('mahcode.sidebar.width', String(w)), sidebar);
    await page.reload({ waitUntil: 'networkidle2' });
    await new Promise((resolve) => setTimeout(resolve, 1500));
  }
  const inner = await page.evaluate(() => [innerWidth, innerHeight]);
  if (inner[0] !== width || inner[1] !== height) throw new Error(`viewport is ${inner}, not ${width},${height}`);
  const close = async () => {
    await browser.close();
    fs.rmSync(profile, { recursive: true, force: true });
  };
  return { page, close };
}

/** The first-run screen: add this daemon through the app's own dialog. */
async function connect(page) {
  await page.locator('::-p-text(Add server)').click();
  await page.locator('input[placeholder="Workstation"]').fill('Laptop');
  await page.locator('::-p-text(Save)').click();
  await new Promise((resolve) => setTimeout(resolve, 800));
  await page.locator('::-p-text(http://127.0.0.1)').click();
  await new Promise((resolve) => setTimeout(resolve, 2000));
}

/** Click the first visible element whose text is exactly `text`. */
export async function clickText(page, text, selector = 'button,a,[role=button],[role=tab],[role=treeitem],span,div') {
  const handle = await page.waitForFunction(
    (selector, text) =>
      [...document.querySelectorAll(selector)]
        .reverse()
        .find((el) => el.textContent.trim() === text && el.getClientRects().length),
    { timeout: 10_000 },
    selector,
    text,
  );
  await handle.asElement().click();
}
