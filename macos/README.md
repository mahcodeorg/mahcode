# mahcode for macOS (thin client)

A native macOS app that shows the same web UI as the browser and Android
clients (`frontend/dist`) and connects to any mahcode server: the local daemon
(`http://127.0.0.1:4040`), a cloud daemon, or machines paired through the
relay. It uses plain Swift, AppKit and `WKWebView`, with no Electron, Tauri or
Xcode project. The bundle is about 1.2 MB: a 156 KB executable plus the bundled web UI, so no network is needed to load the UI itself.

- Apple Silicon (arm64), macOS 13 or later.
- Builds with the Command Line Tools only (`swiftc`, `codesign`, `sips`,
  `iconutil`) plus `npm`.

## Build and install

```sh
./scripts/macos-app.sh              # npm build + swiftc + bundle -> target/macos/mahcode.app
./scripts/macos-app.sh --skip-web   # reuse the existing frontend/dist
./scripts/macos-app.sh --install    # also copy to /Applications (Raycast/Spotlight) and register mahcode:// links
./scripts/macos-app.sh --dmg        # also write target/macos/mahcode-<version>-arm64.dmg (~0.5 MB)
./scripts/macos-app.sh --test       # run the Swift unit-test harness (macos/Tests)
```

The app is ad-hoc signed with the hardened runtime. It is not notarized: a copy
downloaded from elsewhere needs a right-click, then Open, the first time.

## Connecting to a daemon

The page is served from the custom origin `mahcode-app://app`. A daemon must
allow that origin, just as it allows the Android app's `https://localhost`. Put it
in the git-ignored `local.env` at the repository root (template:
`local.env.example`), which `mahcode server install` copies into
`~/.config/mahcode/daemon.env` for the daemon service:

```sh
MAHCODE_ALLOWED_ORIGINS=https://localhost,mahcode-app://app
```

Then run `mahcode server install && mahcode server restart` (or
`./scripts/daemon.sh deploy`). The daemon runs under launchd, so macOS attributes
its permission prompts to `mahcode` itself. See
[`docs/guides/local-config.md`](../docs/guides/local-config.md).

The Helm chart's default `allowedOrigins` already includes it. Relay
connections need no origin setting, because the relay does not check `Origin`.

## How it works

| Piece | File |
| --- | --- |
| App entry point, deep links (`application(_:open:)`) | `Sources/main.swift`, `Sources/AppDelegate.swift` |
| Window, `WKWebView`, link policy (http/https links go to the default browser) | `Sources/WebWindowController.swift` |
| `mahcode-app://app/` asset server (MIME types, SPA fallback, traversal guard) | `Sources/SchemeHandler.swift`, `Sources/WebAssets.swift` |
| `mahcodeMac` bridge (Keychain storage, open external URL, drain links) | `Sources/Bridge.swift`, `Sources/BridgeRequest.swift` |
| Keychain (service `dev.mahcode.app`, after first unlock, this device only) | `Sources/Keychain.swift` |
| Pairing-link buffer for cold launch and reloads | `Sources/DeepLinkQueue.swift` |
| Menus (Edit menu for Cmd+C/V/X/A/Z, Reload, zoom) | `Sources/MainMenu.swift` |

On the frontend, `src/lib/platform.ts` detects the app through
`window.webkit.messageHandlers.mahcodeMac`. `src/store/platformVault.ts` stores
remembered tokens and relay secrets in the Keychain. `src/lib/deepLinks.ts`
first drains the pairing links that arrived before the page loaded, then
listens for `mahcode:deeplink` window events.

### Keychain note

An ad-hoc signed build has no keychain-access-group entitlement, so items go to
the login keychain. Each item's access list trusts the exact build that wrote
it. After a rebuild, macOS may ask once to allow the new build to read existing
items; choose "Always Allow".

### Web Inspector

The Web Inspector is disabled by default. Enable it with
`MAHCODE_WEB_INSPECTOR=1 open target/macos/mahcode.app` or with
`defaults write dev.mahcode.app WebInspector -bool YES`.

## Stop Keychain password prompts after rebuilds

Ad-hoc signing changes the app's signature on every build, so macOS forgets
"Always Allow" and asks for your login password for stored tokens. Run once,
in your own terminal:

```bash
./scripts/macos-signing-setup.sh   # self-signed "mahcode Local Signing" identity in its own keychain
./scripts/macos-app.sh --install   # now signed with the stable identity
```

Open mahcode and click **Always Allow** on each prompt one last time.
