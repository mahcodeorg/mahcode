# mahcode web

A standalone, mobile-first web client for the `mahcode` daemon. It is a static SPA (Vite + React 18 + TypeScript + Tailwind), so it can be wrapped as an Android app with Capacitor.

## Develop

```sh
npm install
VITE_DEV_PROXY_TARGET=http://127.0.0.1:4040 npm run dev
```

Open the dev server and add a server whose base URL is the dev server origin (for example `http://localhost:5173`). The Vite proxy forwards `/api` (REST and WebSocket) to the daemon and rewrites `Origin`, so the daemon's same-origin checks pass without CORS.

Without the proxy, a server entry can point straight at a daemon (`http://192.168.1.10:4040`). Browsers then send cross-origin requests; start the daemon with that origin in `MAHCODE_ALLOWED_ORIGINS`. See "Server requirements" below.

## Scripts

| Script | What it does |
| --- | --- |
| `npm run dev` | Vite dev server (optional `/api` proxy via `VITE_DEV_PROXY_TARGET`) |
| `npm run build` | `tsc -b` + production bundle in `dist/` (relative asset paths) |
| `npm test` | Vitest unit tests (event reducer, history hydration, server store) |
| `npm run cap:sync` | Build, then `cap sync` (Android and iOS) |
| `npm run android:open` | Open the Android project in Android Studio |
| `npm run ios:open` | Open the iOS workspace in Xcode |

## Android (Capacitor)

Requires a JDK and the Android SDK / Android Studio. These are not set up on the authoring machine, so the native project is not committed yet.

```sh
npm install
npm run build
npx cap add android      # once: creates ./android
npm run cap:sync         # after every web change
npm run android:open     # build/run from Android Studio
```

`capacitor.config.ts` uses `appId: dev.mahcode.app` and `server.androidScheme: 'https'`, so the app runs at `https://localhost`. Before the app can talk to a daemon:

- **Cleartext HTTP:** the app only talks cleartext to `localhost`/`127.0.0.1` (USB `adb reverse`, below); `allowMixedContent` is off. Serve remote daemons over HTTPS.
- **CORS / Origin:** see the next section.

### USB development setup (no network setup needed)

```sh
# one-time tooling (no sudo)
brew install --cask android-platform-tools android-commandlinetools
brew install openjdk@21
export JAVA_HOME=/opt/homebrew/opt/openjdk@21/libexec/openjdk.jdk/Contents/Home
export ANDROID_HOME=/opt/homebrew/share/android-commandlinetools
yes | sdkmanager --licenses && sdkmanager "platform-tools" "platforms;android-35"

# phone: Developer options -> USB debugging on, USB mode "File transfer", accept the RSA prompt
# put MAHCODE_ALLOWED_ORIGINS=https://localhost,mahcode-app://app in local.env (or ~/.config/mahcode/daemon.env), then:
mahcode server install && mahcode server restart
npm run build && npx cap sync android
(cd android && ./gradlew assembleDebug)
adb reverse tcp:4040 tcp:4040          # phone localhost:4040 -> Mac daemon over USB
adb install -r android/app/build/outputs/apk/debug/app-debug.apk
```

In the app add server `http://localhost:4040` (no token). The network security config permits cleartext only for `localhost`/`127.0.0.1`; remote daemons must be HTTPS and list `https://localhost` in `MAHCODE_ALLOWED_ORIGINS`. `adb reverse` resets when the cable is unplugged.

## iOS (Capacitor)

The Xcode project lives in `ios/` (CocoaPods; the ML Kit QR plugin has no Swift Package). Requires Xcode and `pod`. Minimum iOS is 15.5 (ML Kit 7); the Podfile lifts every pod to that target.

```sh
npm run cap:sync                     # build + copy web assets + pod install
npm run ios:open                     # run on a simulator or device from Xcode

# simulator build from the command line
(cd ios/App && xcodebuild -workspace App.xcworkspace -scheme App \
  -sdk iphonesimulator -destination 'generic/platform=iOS Simulator' build)
```

- **Origin:** the app runs at `capacitor://localhost`. A daemon reached directly (simulator → `http://localhost:4040`) must list it: `MAHCODE_ALLOWED_ORIGINS=capacitor://localhost,…` in `local.env` / `~/.config/mahcode/daemon.env`, then `mahcode server restart`. A phone outside the Mac uses **Pair via relay** (QR or `mahcode://pair` link), which needs no origin setup.
- **Native pieces:** tokens in the iOS Keychain (`@aparajita/capacitor-secure-storage`), QR scanning through the ML Kit plugin's camera view (`NSCameraUsageDescription`), `mahcode://pair` registered in `CFBundleURLTypes`, app icon from `ios/AppIcon.svg`.
- **TestFlight:** team `N853W9Q344`, bundle id `dev.mahcode.app`, App Store Connect app "mahcode" (iPhone only), internal group "Internal" with automatic distribution. Bump `CURRENT_PROJECT_VERSION` (build N) and `MARKETING_VERSION` (`1.0.N`, always with the patch part so TestFlight shows which build it is) in `ios/App/App.xcodeproj`, then:

  ```sh
  npm run cap:sync
  cd ios/App
  # system PATH: Homebrew rsync 3.x breaks Xcode's export ("exportArchive Copy failed")
  env PATH=/usr/bin:/bin:/usr/sbin:/sbin xcodebuild -workspace App.xcworkspace -scheme App \
    -configuration Release -destination 'generic/platform=iOS' \
    -archivePath ../build/mahcode.xcarchive -allowProvisioningUpdates archive
  env PATH=/usr/bin:/bin:/usr/sbin:/sbin xcodebuild -exportArchive \
    -archivePath ../build/mahcode.xcarchive -exportOptionsPlist ../build/ExportOptions.plist \
    -exportPath ../build/export -allowProvisioningUpdates \
    -authenticationKeyPath ~/apple-signing/AuthKey_PNX776L4UV.p8 \
    -authenticationKeyID PNX776L4UV -authenticationKeyIssuerID b0b6e5ca-3cd8-43b6-992e-5c53e65b03ae
  ```

  `ios/build/ExportOptions.plist` (git-ignored): `method` = `app-store-connect`, `destination` = `upload`, `teamID` = `N853W9Q344`, `signingStyle` = `automatic`.

  **Upload auth:** use the App Store Connect API key, not the Xcode account. The Xcode login (`en.varg@me.com`) expires and the export then fails with `Failed to Use Accounts` / `missing Xcode-Token`. Keys live in `~/apple-signing/` (0600, never commit, never print):
  - `AuthKey_PNX776L4UV.p8`: the working key (the visky project uses the same one). Issuer `b0b6e5ca-3cd8-43b6-992e-5c53e65b03ae`.
  - `AuthKey_KNCH5ZX7RR.p8`: dead. App Store Connect rejects it with `Auth error` (Code 1235).

- **TestFlight for macOS:** the same app record "mahcode" (`dev.mahcode.app`) carries the macOS platform; ship the same `1.0.N` / `N` as the iOS build:

  ```sh
  ./scripts/macos-mas.sh --version 1.0.N --build N --upload
  ```

  It builds the thin client, signs it with the App Sandbox (`macos/entitlements.mas.plist`, outgoing network only) and the "3rd Party Mac Developer Application/Installer" identities, embeds the Mac App Store profile `~/apple-signing/mahcode-mas.provisionprofile`, and uploads the `.pkg` with the API key above. Internal group "Internal" gets every build automatically.

## Server requirements

- Auth: when a token is set, HTTP requests send `Authorization: Bearer <token>`. WebSockets use subprotocols `['mahcode.v1', 'mahcode.bearer.<token>']`, and the server must echo `mahcode.v1`.
- Cross-origin: set `MAHCODE_ALLOWED_ORIGINS` on the daemon (for the Android app: `https://localhost`; for a separately hosted web build: its origin). Allowlisted origins get CORS preflight support; when `MAHCODE_API_TOKEN` is set they must send the token on every `/api/*` route. See `docs/session-api.md` ("Cross-origin clients").

## Security notes

- **Token storage.** The server list (name, URL) lives in localStorage; tokens never do unless asked. On Android, tokens are stored with `@aparajita/capacitor-secure-storage` (AES-GCM key in the Android Keystore, ciphertext in app-private SharedPreferences). On the web, the per-server "Remember token on this device" option (default off on web, on in the app) picks localStorage; otherwise the token sits in sessionStorage and is re-prompted after the tab closes. Plaintext tokens saved by older builds are migrated on first launch and then removed from the list (`src/store/serverRepo.ts`).
- **Transport.** Tokens are only sent over HTTPS/WSS or to `localhost`/`127.0.0.1`/`[::1]`; the form refuses other URLs with a token, and the HTTP/WS clients drop or refuse it (`src/store/tokenPolicy.ts`). WebSockets carry the token only in the `mahcode.bearer.` subprotocol, never in the URL. Tokens are never logged.
- **Android.** `allowBackup="false"`, `fullBackupContent="false"` and `data_extraction_rules.xml` exclude all app data from cloud backup and device transfer. WebView debugging follows the build type (Capacitor enables it only for debuggable APKs).
- **Untrusted content.** Agent text and tool output are rendered by react-markdown without raw HTML (`skipHtml`, no rehype-raw); link/image URLs are limited to http/https/mailto (`src/lib/safeUrl.ts`) and links open with `rel="noopener noreferrer"`. Diff highlighting converts highlight.js output into React text segments; nothing uses `dangerouslySetInnerHTML`.

## Layout

```
src/
  api/        types.ts (Rust serde mirrors), http.ts (REST), ws.ts (reconnecting socket)
  session/    state.ts, reducer.ts (SystemEvent → transcript), hydrate.ts (history),
              useSession.ts (subscribe/hydrate/replay + actions), useWorkspaceData.ts
  store/      servers.ts (persisted server list, last model per server)
  components/ servers/, layout/ (workspace, sidebar, new session), session/ (view,
              header, transcript, tool cards, prompts, composer, model picker), ui/
```
