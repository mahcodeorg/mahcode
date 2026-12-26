# Website footage

Films the real, unmodified mahcode web app for `website/src/assets/app/`.

Redo everything (from this folder):

```sh
npm ci && npm run shoot
```

`node shoot.mjs team phone` redoes only the named shots: `team`, `phone`,
`facts`, `compact`, `workers`, `personal`. Contact sheets for review land in
`.tmp/website-media/review/`.

Needs Linux with `bwrap`, `ffmpeg` (libx264, libwebp), Chrome, git, Node 23.6+
and `mahcode` 1.7.0, the release visitors get (`MAHCODE_BIN`, `CHROME_BIN`, `DEMO_PORT`,
`DEMO_MODEL_PORT` override the defaults). Ports 4199 and 4198 must be free.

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
- `team.mjs` with `script-team.mjs` films `team.mp4`, the first clip on the
  page: the website bot looks up the other bots, asks the backend bot and gets
  an answer back. It is filmed twice, each in a sandbox of its own: wide, and
  in the app's phone-width layout (`team-narrow.mp4`).
- `projects.mjs` and `seed.mjs` build the invented projects, bots and history.
- `reviewer.mjs` with `script-reviewer.mjs` films `workers.mp4`: the model
  holds each worker's last sentence until the shot releases it, so they finish
  on cue. It runs last, so its bot is not in the other shots.
- `personal.mjs` with `script-personal.mjs` films `personal.mp4`: three
  personal bots, and a locked bot asking for a folder. It runs last, so those
  bots are not in the other shots.
- Promo footage uses the 2D avatars only, never 3D characters (they are an
  optional extra).
- `shoot.mjs` drives the app; `capture.mjs` records screencast frames, encodes
  them and dissolves the end of each clip into its first frame.

If the UI changes, fix the labels `shoot.mjs` clicks and waits for.
