# Picture fixtures

Invented data only: no keys, no real paths. Every picture the app makes can be made from a
folder here, and the web side can be made from the same data. Run from `rune-app/` with a
built `mahcode-app` (`cargo build`, binary in the shared target dir). Point `HOME` and
`XDG_STATE_HOME` at a scratch folder so the app keeps its own state there:

    export XDG_STATE_HOME=$PWD/.tmp/state HOME=$PWD/.tmp/state/home; mkdir -p $HOME

Common flags: `--rune-at 1.5 --prefer reduce-motion --rune-snap <png>`; `--rune-size WxH`,
`--rune-theme dark|light`, `--rune-script <json>` (a Rune script: steps like
`{"type":"click","key":"menu","t":0.3}` and `{"type":"type","text":"…","t":0.6}`).

## `demo/` itself (Cards, Markdown, Nova; memories, usage)

Earlier pictures: `--fixtures demo --bot Cards …`. The Memories page also reads
`memories.json`, `memory-runs.json`, `memory-settings.json` (A3).

## `demo/l1/` (window frame: rail, header bar, phone drawer)

Bots Gardener and Waterer in the project `greenhouse`, empty chats. Web side: the same two bots
in a project `greenhouse` on a throwaway daemon (port 4141, never 4040): see `l1/web/WEB.md`.
`l1/name.txt` gives the server an invented name ("Local") instead of the folder path.

    F=demo/l1
    mahcode-app --fixtures $F --bot Gardener --rune-size 1440x900 --rune-theme dark  --rune-at 1.5 --prefer reduce-motion --rune-snap app-wide-dark.png
    mahcode-app --fixtures $F --bot Gardener --rune-size 1440x900 --rune-theme light --rune-at 1.5 --prefer reduce-motion --rune-snap app-wide-light.png
    mahcode-app --fixtures $F --bot Gardener --rune-size 390x844  --rune-theme dark  --rune-at 1.5 --prefer reduce-motion --rune-snap app-phone-dark.png
    mahcode-app --fixtures $F --bot Gardener --rune-size 360x740  --rune-theme light --rune-at 1.5 --prefer reduce-motion --rune-snap app-s360-light.png
    mahcode-app --fixtures $F --bot Gardener --rune-size 760x844  --rune-theme dark  --rune-at 1.5 --prefer reduce-motion --rune-snap app-s760-dark.png
    # drawer open (the script presses the menu button):
    mahcode-app --fixtures $F --bot Gardener --rune-size 390x844  --rune-theme dark  --rune-at 1.5 --prefer reduce-motion --rune-script $F/drawer.json --rune-snap app-drawer-dark.png

(Each size and theme combination works the same way. The app also takes Rune's own short flags `--snap`, `--size`, `--theme`, `--settle`; the `--rune-*` ones are used here.)

## `demo/p1-1/` (every worker and normal session is a full chat)

Bot `Cards` with two worker sessions: `w-idle` (idle) and `w-run` (running), each with messages.

    F=demo/p1-1/fixtures
    mahcode-app --fixtures $F --bot Cards --open-session w-run  --rune-size 1200x820 --rune-theme dark --rune-at 1.5 --prefer reduce-motion --rune-snap worker_dark_running.png
    # draft pictures: click the message box and type (typed.json), sizes 1200x820 and 390x844:
    mahcode-app --fixtures $F --bot Cards --open-session w-idle --rune-script demo/p1-1/typed.json --rune-size 1200x820 --rune-theme dark --rune-at 1.5 --prefer reduce-motion --rune-snap draft_dark.png

## `demo/l3/` (status bar, usage popover)

`demo/usage.json` and `demo/quota-warmup.json` hold the invented usage; `hist.json` the history
for the web side. `proxy.cjs` (port 4142) answers the usage routes itself and forwards the rest
to the throwaway daemon on 4141; `shot.cjs` takes the web pictures through headless Chrome;
`shots.sh` takes the app ones (wide, phone, popover via `click.json`, hover via `hover.json`,
row via `row.json`). Note: the original `fx` folder of this set (a link to a fixtures folder
named after the local server) was not kept; the app side uses `demo/` itself (`--fixtures demo`).

## `demo/onboarding/` (the first-start guide, PARITY 26)

No bots and `onboarding.json` with `"show": true`, so the guide opens by itself. The engines are
in `onboarding-setup.json`, the invented sign-in of Connect in `engine-connect.json`, the folder
browser's listing in `folders.json`. Later steps are reached with `--rune-script` clicks
(`setup-continue`, `setup-later`, `setup-connect-codex`, `setup-folder-existing`, `setup-browse`).

    mahcode-app --fixtures demo/onboarding --rune-size 1280x820 --rune-theme dark --rune-at 1.5 --prefer reduce-motion --rune-snap step1.png
