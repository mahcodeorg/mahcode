# Runbook: Connect a Phone or macOS App

Use this runbook when the user wants to connect their iPhone, Android phone, or
macOS desktop app to their `mahcode` daemon.

Follow [`README.md`](README.md) rules: ask before installing system packages,
never print secrets, and **never** attempt to run `mc relay pair` yourself.

---

## Prerequisites

1. **Daemon running:** `mahcode server status` reports healthy.
2. **Relay connected (for mobile / remote access):** `mahcode relay status`
   reports `online`. If not, complete [`relay.md`](relay.md) first.

---

## Step 1: Install the Client App

Ask the user which device they are connecting:

### Option A: iPhone (iOS)
- **Nothing to build.** The iOS app is distributed via **TestFlight** (currently
  invite-only; a public TestFlight link is coming).
- Tell the user to open TestFlight on their iPhone and install **mahcode** once
  they have an invite.

### Option B: macOS App
- **Nothing to build.** The macOS app (Apple Silicon, macOS 13+) is distributed via
  **TestFlight**, like the iPhone app (currently invite-only; a public link is coming).
  Tell the user to install **mahcode** from TestFlight on their Mac.
- Building it locally (`./scripts/macos-app.sh --install`) is only for contributors.
- If connecting directly to the local daemon (without relay), ensure
  `MAHCODE_ALLOWED_ORIGINS` in `local.env` includes `mahcode-app://app` and run
  `mahcode server install && mahcode server restart`.

### Option C: Android (Self-Built Debug APK)
There is no Play Store release yet; build and install the debug APK over USB
from `frontend/` (the Capacitor Android project already exists in `frontend/android/`).

1. **Check prerequisites:**
   ```bash
   uname -s
   command -v node npm java adb sdkmanager
   adb devices
   ```
   Requires: Node.js 20+, JDK 21, Android SDK (`platform-tools`, `platforms;android-35`),
   and an Android phone connected via USB with **Developer options → USB debugging**
   enabled and the RSA prompt accepted.

2. **Ask the user** before installing missing Android tooling (e.g. on macOS with
   Homebrew: `brew install --cask android-platform-tools android-commandlinetools`
   and `brew install openjdk@21`, plus `sdkmanager --licenses && sdkmanager "platform-tools" "platforms;android-35"`).

3. **Build and install the debug APK:**
   ```bash
   cd frontend
   npm install
   npm run cap:sync          # runs npm run build + npx cap sync
   (cd android && ./gradlew assembleDebug)
   adb devices               # confirm device shows "device" (not "unauthorized")
   adb install -r android/app/build/outputs/apk/debug/app-debug.apk
   ```
   (Source of truth: [`frontend/package.json`](../../frontend/package.json) and
   [`frontend/README.md`](../../frontend/README.md#android-capacitor).)

---

## Step 2: Pair the Device (Human-in-the-Loop)

`mahcode relay pair` (or `mc relay pair`) **refuses to run without an interactive
TTY and refuses inside agent tool processes**. You cannot run it for the user.

Instruct the user to do the following in **their own terminal**:

1. Run:
   ```bash
   mahcode relay pair
   ```
   It prints a QR code, a `mahcode://pair?...` link, and a 5-minute expiry.
2. On the phone / app:
   - **iOS / Android:** Open **Servers → Pair via relay → Scan QR code** (or
     paste/tap the `mahcode://pair?...` link) and tap **Pair**.
   - **macOS / Browser:** Open **Servers → Pair via relay**, paste the link,
     and click **Pair**.
3. The app displays a **fingerprint** and a **6-digit code**. The terminal shows
   the device name, platform, and fingerprint.
4. Tell the user to verify the fingerprints match, then type the **6-digit code**
   into their terminal to approve.

---

## Step 3: Verify

After the user completes pairing, run:

```bash
mahcode relay devices
```

Expected: the new device appears in the list with its id, name, platform, and
last-seen timestamp.

---

## Common Failures & Fixes

| Symptom | Cause & Fix |
|---|---|
| `mahcode relay pair` refuses to start | It was invoked by an agent or non-interactive shell. Ask the user to run it directly in their terminal. |
| `adb devices` shows `unauthorized` | User must unlock the phone and accept the *"Allow USB debugging?"* prompt. |
| `./gradlew assembleDebug` fails with Java version error | Ensure `JAVA_HOME` points to JDK 21 (e.g. on macOS Homebrew: `export JAVA_HOME=/opt/homebrew/opt/openjdk@21/libexec/openjdk.jdk/Contents/Home`). |
| `sdkmanager` license error | Run `yes \| sdkmanager --licenses` and ensure `ANDROID_HOME` is set. |
| App says *"Machine is offline"* | Local daemon is stopped or relay tunnel is down. Run `mahcode server status` and `mahcode relay status`. |

---

## Never Do

- Never try to automate, wrap, or pipe input into `mahcode relay pair`.
- Never print or log pairing links or relay tokens.
- Never install Android SDK / JDK packages without asking the user first.
