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
| `npm run cap:sync` | Build, then `cap sync android` |
| `npm run android:open` | Open the Android project in Android Studio |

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

- **Cleartext HTTP:** a daemon on `http://<lan-ip>:4040` is mixed content from `https://localhost`. Either serve the daemon over HTTPS, or set `server.androidScheme: 'http'` and allow cleartext traffic (`android:usesCleartextTraffic="true"` or a network security config) in `android/app/src/main/AndroidManifest.xml`.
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
MAHCODE_ALLOWED_ORIGINS=https://localhost ./scripts/daemon.sh restart   # from repo root
npm run build && npx cap sync android
(cd android && ./gradlew assembleDebug)
adb reverse tcp:4040 tcp:4040          # phone localhost:4040 -> Mac daemon over USB
adb install -r android/app/build/outputs/apk/debug/app-debug.apk
```

In the app add server `http://localhost:4040` (no token). The network security config permits cleartext only for `localhost`/`127.0.0.1`; remote daemons must be HTTPS and list `https://localhost` in `MAHCODE_ALLOWED_ORIGINS`. `adb reverse` resets when the cable is unplugged.

## Server requirements

- Auth: when a token is set, HTTP requests send `Authorization: Bearer <token>`. WebSockets use subprotocols `['mahcode.v1', 'mahcode.bearer.<token>']`, and the server must echo `mahcode.v1`.
- Cross-origin: set `MAHCODE_ALLOWED_ORIGINS` on the daemon (for the Android app: `https://localhost`; for a separately hosted web build: its origin). Allowlisted origins get CORS preflight support; when `MAHCODE_API_TOKEN` is set they must send the token on every `/api/*` route. See `docs/session-api.md` ("Cross-origin clients").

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
