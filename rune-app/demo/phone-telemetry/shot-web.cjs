// Usage: node rune-app/demo/phone-telemetry/shot-web.cjs <dir-with-web-token.txt> <out-dir>
// Web UI on :5174 proxying to throwaway daemon on :4141.
const { spawn } = require('child_process');
const fs = require('fs');
const path = require('path');

const CH = '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome';
const URL = 'http://127.0.0.1:5174/';
const TOK = path.resolve(process.argv[2] || '.');
const OUT = path.resolve(process.argv[3] || '.');
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

(async () => {
  const prof = fs.mkdtempSync(path.join(OUT, 'chrome-'));
  const c = spawn(
    CH,
    ['--headless=new', '--remote-debugging-port=9336', '--user-data-dir=' + prof, '--no-first-run', 'about:blank'],
    { stdio: 'ignore' },
  );
  await sleep(2500);
  const tabs = await (await fetch('http://127.0.0.1:9336/json')).json();
  const ws = new WebSocket(tabs.find((t) => t.type === 'page').webSocketDebuggerUrl);
  await new Promise((r) => (ws.onopen = r));
  let id = 0;
  const pend = {};
  ws.onmessage = (e) => {
    const m = JSON.parse(e.data);
    if (m.id && pend[m.id]) {
      pend[m.id](m.result);
      delete pend[m.id];
    }
  };
  const cmd = (method, params = {}) =>
    new Promise((r) => {
      const i = ++id;
      pend[i] = r;
      ws.send(JSON.stringify({ id: i, method, params }));
    });
  const ev = async (x) => (await cmd('Runtime.evaluate', { expression: x, returnByValue: true, awaitPromise: true })).result?.value;
  const snap = async (f) => {
    const r = await cmd('Page.captureScreenshot', { format: 'png' });
    fs.writeFileSync(path.join(OUT, f), Buffer.from(r.data, 'base64'));
  };
  const clickSel = (sel, txt) =>
    ev(`(()=>{const e=[...document.querySelectorAll('${sel}')].find(b=>${txt ? `b.textContent.trim()==='${txt}'` : 'true'});if(e){e.click();return true}return false})()`);
  const clickText = (txt) =>
    ev(`(()=>{const e=[...document.querySelectorAll('*')].filter(e=>e.children.length===0&&e.textContent.trim()==='${txt}'&&e.getClientRects().length).pop();if(e){e.click();return true}return false})()`);
  const tok = fs.readFileSync(path.join(TOK, 'web-token.txt'), 'utf8').trim();

  for (const theme of ['dark', 'light']) {
    // Phone 390x844
    await cmd('Emulation.setDeviceMetricsOverride', { width: 390, height: 844, deviceScaleFactor: 2, mobile: true });
    await cmd('Emulation.setTouchEmulationEnabled', { enabled: true });
    await cmd('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-color-scheme', value: theme }] });
    await cmd('Page.navigate', { url: URL });
    await sleep(2000);
    await ev(`localStorage.setItem('mahcode.servers.v1',JSON.stringify([{id:'local',name:'Local',baseUrl:'${URL.replace(/\/$/, '')}',hasToken:true,rememberToken:true}]));localStorage.setItem('mahcode.selectedServer.v1','local');localStorage.setItem('mahcode.token.v1.local','${tok}');localStorage.setItem('mahcode.settings.v1',JSON.stringify({theme:'${theme}',fontSize:'default',sendOnEnter:true}))`);
    await cmd('Page.navigate', { url: URL });
    await sleep(2500);
    await clickSel('button', 'Skip');
    await sleep(800);

    await clickSel('[aria-label="Open menu"]');
    await sleep(800);
    await clickText('Gardener');
    await sleep(1500);
    await snap(`web-phone-bot-${theme}.png`);

    await clickSel('[aria-label="Session overview"]');
    await sleep(600);
    await snap(`web-phone-overview-${theme}.png`);
    await ev(`document.dispatchEvent(new KeyboardEvent('keydown',{key:'Escape',bubbles:true}))`);
    await sleep(400);

    await ev(`(()=>{const e=[...document.querySelectorAll('button')].find(b=>(b.getAttribute('aria-label')||'').startsWith('Session telemetry'));if(e){e.click();return true}return false})()`);
    await sleep(600);
    await snap(`web-phone-telemetry-${theme}.png`);
    await ev(`document.dispatchEvent(new KeyboardEvent('keydown',{key:'Escape',bubbles:true}))`);
    await sleep(400);

    await clickSel('[aria-label="Open menu"]');
    await sleep(800);
    await clickText('Demo Session');
    await sleep(1500);
    await snap(`web-phone-session-${theme}.png`);

    // Desktop 1280x800: bot chat + telemetry panel open via Cmd/Ctrl+I, then normal session + telemetry panel open
    await cmd('Emulation.setDeviceMetricsOverride', { width: 1280, height: 800, deviceScaleFactor: 2, mobile: false });
    await cmd('Emulation.setTouchEmulationEnabled', { enabled: false });
    await cmd('Page.navigate', { url: URL });
    await sleep(2500);
    await clickText('Gardener');
    await sleep(1200);
    await ev(`window.dispatchEvent(new KeyboardEvent('keydown',{key:'i',ctrlKey:true,bubbles:true}))`);
    await sleep(600);
    await snap(`web-desktop-telemetry-${theme}.png`);
    await ev(`window.dispatchEvent(new KeyboardEvent('keydown',{key:'i',ctrlKey:true,bubbles:true}))`);
    await sleep(300);

    await clickText('Demo Session');
    await sleep(1200);
    await ev(`window.dispatchEvent(new KeyboardEvent('keydown',{key:'i',ctrlKey:true,bubbles:true}))`);
    await sleep(600);
    await snap(`web-desktop-session-telemetry-${theme}.png`);
  }

  c.kill();
  await sleep(400);
  try { fs.rmSync(prof, { recursive: true, force: true, maxRetries: 5 }); } catch {}
  process.exit(0);
})();
