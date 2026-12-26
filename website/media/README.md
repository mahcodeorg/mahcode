# Website footage

Films the real, unmodified mahcode web app for `website/src/assets/app/`.

Redo everything (from this folder):

```sh
npm ci && npm run shoot
```

`node shoot.mjs hero phone` redoes only the named shots: `hero`, `workers`,
`phone`, `facts`, `compact`, `workers`, `personal`. Contact sheets for review land in
`.tmp/website-media/review/`.

Needs Linux with `bwrap`, `ffmpeg` (libx264, libwebp), Chrome, git, Node 23.6+,
a graphics card (for `personal`) and an installed `mahcode` (`MAHCODE_BIN`,
`CHROME_BIN`, `DEMO_PORT`, `DEMO_MODEL_PORT`, `DEMO_AVATAR_PORT` override the
defaults). Ports 4199, 4198 and 4197 must be free.

To film the current source without installing it (from the repository root):

```sh
(cd frontend && npm ci && npm run build) && cargo build --release -p mahcode-cli
cd website/media && npm ci && MAHCODE_BIN=$PWD/../../target/release/mahcode npm run shoot
```

## How it works

- `sandbox.mjs` runs a throwaway daemon under bubblewrap with a made-up
  `/home/demo`, so no real data or path can get into a frame.
- `mock-model.mjs` with `script-chat.mjs` and `script-memory.mjs` is the "Demo
  model". Workers, wake-ups, compaction and Bot Context updates are the
  daemon's own.
- `projects.mjs` and `seed.mjs` build the invented projects, bots and history.
- `reviewer.mjs` with `script-reviewer.mjs` films `workers.mp4`: the model
  holds each worker's last sentence until the shot releases it, so they finish
  on cue. It runs last, so its bot is not in the other shots.
- `personal.mjs` with `script-personal.mjs` films `personal.mp4`: three
  personal bots, a 3D character beside the composer, and a locked bot asking for
  a folder. It runs last, so those bots are not in the other shots.
- `avatar-server.mjs` gives the daemon Haru, Iro and the motion clips from
  `assets/avatars-3d/` (`MAHCODE_AVATARS_3D_URL`), and nothing else. Keep other
  characters out of the footage, and do not open the avatar picker on camera.
- Headless Chrome draws the characters only with the graphics card switched on
  (`gpu` in `browser.mjs`, ANGLE over EGL). Without it the app shows their
  portraits and the shot times out.
- `shoot.mjs` drives the app; `capture.mjs` records screencast frames, encodes
  them and dissolves the end of each clip into its first frame.

If the UI changes, fix the labels `shoot.mjs` clicks and waits for.
