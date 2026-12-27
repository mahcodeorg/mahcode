# mahcode for Linux (thin WebKitGTK client)

A native Linux Rust wrapper (`mahcode-gui`) built with GTK3 and WebKitGTK 4.1 (`webkit2gtk-4.1`) that hosts the mahcode web UI without launching Chromium or browser extensions.

## Prerequisites

- Rust toolchain (`cargo`)
- `pkg-config`, GTK 3 (`gtk+-3.0`), and WebKitGTK 4.1 (`webkit2gtk-4.1`) development headers

## Build and install

```sh
./scripts/linux-app.sh --install            # Release build + install mahcode-gui, icon, and Mahcode.desktop
./scripts/linux-app.sh --install --relaunch # Also restart a running mahcode-gui window
./scripts/linux-app.sh --test               # Run unit tests and clippy for linux/
```

Or run `./scripts/reload-all.sh` on Linux — it detects Linux and builds/installs/relaunches `mahcode-gui` automatically (and builds `mahcode.app` when run on macOS).

## URL resolution & flags

- Defaults to `http://127.0.0.1:4040`, reading `MAHCODE_URL`, `HOST`/`PORT`, or `~/.config/mahcode/daemon.env` (normalizing `0.0.0.0` to `127.0.0.1`).
- Override with `--url <URL>` or `MAHCODE_URL=...` (`--url` and `--new-window` open a separate window).
- Enable Web Inspector with `--inspector` or `MAHCODE_WEB_INSPECTOR=1` (`F12` / `Ctrl+Shift+I`).
- Shortcuts: `Ctrl+R` / `F5` reload, `Ctrl+Shift+R` hard reload, `Ctrl+=`/`-`/`0` zoom, `Ctrl+Q` quit.
- Persistent WebKit storage (localStorage, IndexedDB, cookies) lives under `${XDG_DATA_HOME:-~/.local/share}/mahcode/webkit`.

## Blank or broken window

The app lets WebKitGTK draw with the GPU (its DMA-BUF renderer). It turns that off only when the NVIDIA kernel module is loaded, unless it can see that this is a Wayland session with every screen on an Intel or AMD GPU. If your window stays blank or shows garbage, turn it off yourself:

```sh
WEBKIT_DISABLE_DMABUF_RENDERER=1 mahcode-gui
```

That path paints on one CPU core, so large windows scroll noticeably slower. `WEBKIT_DISABLE_DMABUF_RENDERER=0` forces the GPU path (for example on NVIDIA, to see whether it works for you). A value you set always wins. For the desktop launcher, change its `Exec=` line to `env WEBKIT_DISABLE_DMABUF_RENDERER=1 …`.

## Isolated Chrome fallback

If you ever prefer launching the web UI in Chrome/Chromium without sharing your main browser profile or extensions:

```sh
./scripts/linux-chrome-app.sh
```

This starts Chrome/Chromium with `--user-data-dir=${XDG_DATA_HOME:-~/.local/share}/mahcode/chrome-profile`, `--disable-extensions`, and `--app=...`. Pass `--chrome-desktop` to `./scripts/linux-app.sh --install` to also install a separate `Mahcode (Isolated Chrome)` desktop entry.
