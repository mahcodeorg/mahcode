# mahcode for macOS (thin client)

A native macOS app that shows the same web UI as the browser and Android
clients (`frontend/dist`) and connects to any mahcode server: the local daemon
(`http://127.0.0.1:4040`), a cloud daemon, or machines paired through the
relay. It uses plain Swift, AppKit and `WKWebView`, with no Electron, Tauri or
Xcode project. The bundle is about 1.2 MB: a 156 KB executable plus the bundled web UI, so no network is needed to load the UI itself.

- Apple Silicon (arm64), macOS 13 or later.
- Builds locally with the Command Line Tools only (`swiftc`, `codesign`, `sips`,
  `iconutil`) plus `npm` (no hosted download yet).

## Build and install

```sh
./scripts/macos-app.sh              # npm build + swiftc + bundle -> target/macos/mahcode.app + DMG
./scripts/macos-app.sh --skip-web   # reuse the existing frontend/dist
./scripts/macos-app.sh --install    # also copy to /Applications (Raycast/Spotlight) and register mahcode:// links
./scripts/macos-app.sh --dmg        # write target/macos/mahcode-<version>-arm64.dmg (default on; pass --no-dmg to skip)
./scripts/macos-app.sh --notarize   # Developer ID sign, notarize, staple, and spctl-verify the DMG
./scripts/macos-app.sh --test       # run the Swift unit-test harness (macos/Tests)
```

The app is ad-hoc signed with the hardened runtime. It is not notarized: a copy
downloaded from elsewhere needs a right-click, then Open, the first time.

### Mac App Store / TestFlight (`scripts/macos-mas.sh`)

`./scripts/macos-mas.sh` reads signing configuration from the environment or
the git-ignored `local.env` / `.env` file (`scripts/local-env.sh`):

| Variable | Description |
| --- | --- |
| `MAS_APP_CERT` | `"3rd Party Mac Developer Application: ... (TEAM_ID)"` |
| `MAS_PKG_CERT` | `"3rd Party Mac Developer Installer: ... (TEAM_ID)"` |
| `MAS_PROFILE` | Path to the Mac App Store `.provisionprofile` |
| `ASC_KEY_PATH` | Path to the App Store Connect API `.p8` key file |
| `ASC_KEY_ID` | App Store Connect API key ID |
| `ASC_ISSUER_ID` | App Store Connect issuer UUID |

## Connecting to a daemon

The page is served from the custom origin `mahcode-app://app`, which every daemon
allows by default. With no server saved, the app connects to the mahcode on the
same Mac by itself (`127.0.0.1:4040`); no address and no setting are needed. A
daemon with `MAHCODE_API_TOKEN` set still asks for the token.

A daemon older than this default has to list the origin: add it to
`MAHCODE_ALLOWED_ORIGINS` (see
[`docs/guides/local-config.md`](../docs/guides/local-config.md)), then run
`mahcode server install && mahcode server restart`. The daemon runs under
launchd, so macOS attributes its permission prompts to `mahcode` itself.

Relay connections need no origin setting, because the relay does not check `Origin`.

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
"Always Allow" and asks for your login password for stored tokens on every launch.
In addition, self-signed certificates must be marked as a trusted code-signing root
within their private keychain, or macOS marks them `CSSMERR_TP_NOT_TRUSTED` and
refuses to persist Access Control List (ACL) grants.

To set up a permanent, trusted identity:

```bash
./scripts/macos-signing-setup.sh   # creates & trusts "mahcode Local Signing" in its own keychain
./scripts/macos-app.sh --install   # installs /Applications/mahcode.app signed with the stable identity
```

Open mahcode and click **Always Allow** on each Keychain prompt one last time. From
then on, macOS Keychain recognizes the permanent Designated Requirement and reads
stored tokens silently without prompting.

### Troubleshooting: macOS Sequoia "Device Control and Data Access" loop

On macOS 15+ (Sequoia), macOS may repeatedly show a system modal:
> *"mahcode" would like to control this Mac and access your data.*

If this prompt recurs even though the toggle in **System Settings → Privacy & Security → Accessibility**
(labeled *Device Control and Data Access*) is already **ON**:

1. **Why it happens:** macOS TCC stores the exact code requirement (CDHash) from the first time
   the binary was seen. If the binary was previously ad-hoc signed and later re-signed with a
   stable identity, macOS detects a signature mismatch against its cached TCC entry (`Failed to
   match existing code requirement`). Simply toggling the switch does not update the cached hash.
2. **Fix:** Open **System Settings → Privacy & Security → Accessibility**, select **mahcode**,
   and click the **`—` (minus)** button at the bottom of the list to delete the stale entry.
   When mahcode runs next, click **Allow** (or click `+` to add `/Applications/mahcode.app`
   or `~/.cargo/bin/mahcode` freshly). The new, stable signature is recorded and the loop stops.
