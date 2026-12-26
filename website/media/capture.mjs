// Records the page with CDP screencast frames and encodes a looping clip.
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { OUT, WORK, sleep } from './config.mjs';

export async function record(page, name) {
  const dir = path.join(WORK, 'frames', name);
  fs.rmSync(dir, { recursive: true, force: true });
  fs.mkdirSync(dir, { recursive: true });
  const cdp = await page.createCDPSession();
  const frames = [];
  cdp.on('Page.screencastFrame', ({ data, metadata, sessionId }) => {
    const file = path.join(dir, `${String(frames.length).padStart(5, '0')}.jpg`);
    fs.writeFileSync(file, Buffer.from(data, 'base64'));
    frames.push({ file, at: metadata.timestamp });
    cdp.send('Page.screencastFrameAck', { sessionId }).catch(() => {});
  });
  await cdp.send('Page.startScreencast', {
    format: 'jpeg',
    quality: 95,
    everyNthFrame: 1,
  });
  await sleep(300);
  return {
    async stop() {
      await sleep(200);
      const end = Date.now() / 1000;
      await cdp.send('Page.stopScreencast');
      await cdp.detach();
      return { dir, frames, end };
    },
  };
}

/** Frame files at 30 fps: each moment shows the latest frame captured by then. */
function timeline({ frames, end }) {
  const out = [];
  let next = 0;
  for (let at = frames[0].at; at < end; at += 1 / 30) {
    while (next + 1 < frames.length && frames[next + 1].at <= at) next++;
    out.push(frames[next].file);
  }
  return out;
}

const ffmpeg = (...args) => execFileSync('ffmpeg', ['-hide_banner', '-loglevel', 'error', '-y', ...args]);

export function encode(name, take, { crop, width, height, crf = 22, posterFromEnd }) {
  const list = timeline(take);
  const seq = path.join(take.dir, 'seq');
  fs.mkdirSync(seq, { recursive: true });
  list.forEach((file, i) => fs.symlinkSync(file, path.join(seq, `${String(i).padStart(5, '0')}.jpg`)));
  const fade = 0.5;
  const length = list.length / 30;
  // The frames are full-range JPEG; players expect limited-range yuv420p.
  const scale = `scale=${width}:${height}:flags=lanczos:in_range=pc:out_range=tv`;
  const shape = [crop && `crop=${crop}`, scale, 'fps=30', 'format=yuv420p']
    .filter(Boolean)
    .join(',');
  const video = path.join(OUT, `${name}.mp4`);
  fs.mkdirSync(OUT, { recursive: true });
  // The end dissolves into the first frame, so the loop has no jump.
  ffmpeg(
    '-framerate', '30', '-i', path.join(seq, '%05d.jpg'),
    '-loop', '1', '-framerate', '30', '-t', String(fade + 0.05), '-i', list[0],
    '-filter_complex',
    `[0:v]${shape},tpad=stop_mode=clone:stop_duration=${fade},settb=AVTB[a];` +
      `[1:v]${shape},settb=AVTB[b];` +
      `[a][b]xfade=transition=fade:duration=${fade}:offset=${length.toFixed(3)},format=yuv420p[v]`,
    '-map', '[v]', '-an', '-c:v', 'libx264', '-preset', 'veryslow', '-tune', 'animation', '-crf', String(crf),
    '-pix_fmt', 'yuv420p', '-color_range', 'tv', '-r', '30', '-movflags', '+faststart', video,
  );
  // The first frame, unless the shot asks for one from near its end.
  const at = posterFromEnd ? ['-ss', (length - posterFromEnd).toFixed(3)] : [];
  ffmpeg(...at, '-i', video, '-frames:v', '1', '-c:v', 'libwebp', '-quality', '88', path.join(OUT, `${name}-poster.webp`));
  contactSheet(name, video);
  return length + fade;
}

function contactSheet(name, video) {
  const review = path.join(WORK, 'review');
  fs.mkdirSync(review, { recursive: true });
  const total = Number(
    execFileSync('ffprobe', ['-v', 'error', '-count_packets', '-select_streams', 'v', '-show_entries', 'stream=nb_read_packets', '-of', 'csv=p=0', video], { encoding: 'utf8' }),
  );
  const picks = Array.from({ length: 8 }, (_, i) => Math.round((i * (total - 1)) / 7));
  ffmpeg(
    '-i', video,
    '-vf', `select='${picks.map((n) => `eq(n\\,${n})`).join('+')}',scale=960:-1:flags=lanczos,tile=2x4:padding=8:color=white`,
    '-frames:v', '1', '-update', '1', path.join(review, `${name}.png`),
  );
}

export async function still(page, name, quality) {
  const png = path.join(WORK, `${name}.png`);
  await page.screenshot({ path: png });
  fs.mkdirSync(OUT, { recursive: true });
  ffmpeg('-i', png, '-c:v', 'libwebp', '-quality', String(quality), '-compression_level', '6', path.join(OUT, `${name}.webp`));
}
