# Building `mahcode-app` Preview Builds

Preview builds use the `preview-id` Cargo feature (or compile-time `MAHCODE_APP_ID` / `MAHCODE_APP_NAME` environment variables) so they live beside existing `mahcode-app` / `dev.mahcode.app` installs without touching their state or keychain entries:

- **Default dev build:** state dir `~/.local/state/mahcode-app`, keychain service `com.mahcode.app.server-token`, app id `mahcode-app`.
- **Preview build (`--features preview-id`):** state dir `~/.local/state/dev.mahcode.native` (or `files_dir()/dev.mahcode.native` on Android), keychain service `dev.mahcode.native.server-token`, bundle / application id `dev.mahcode.native`, display name `mahcode Native`.

The constants are in [`src/model/app_id.rs`](src/model/app_id.rs).

**Later, when this app replaces today's mahcode apps:** the id becomes `dev.mahcode.app` and the name `mahcode`. Build with `MAHCODE_APP_ID=dev.mahcode.app` instead of `preview-id`, and change the id, the name and the two provider authorities in `AndroidManifest.xml` and the `--id` / `--name` values below. That id already keeps the dev build's state folder and keychain service, so desktop users of the dev build keep their servers and tokens. Until then, never build with this id for others: it would replace their current app.

---

## Common Prerequisites

Use Rust `1.100.1` and install `rune-cli` from the pinned Rune revision (`189d532b` in `Cargo.toml`):

```sh
export PATH="$HOME/.rustup/toolchains/1.100.1-aarch64-apple-darwin/bin:$HOME/.cargo/bin:$PATH"
export CARGO_NET_GIT_FETCH_WITH_CLI=true

rustup target add aarch64-linux-android aarch64-apple-ios-sim

RUNE_CHECKOUT="$(echo ~/.cargo/git/checkouts/rune-*/189d532*)"
cargo install --locked --path "$RUNE_CHECKOUT/crates/rune-cli"
```

If a parent `.cargo/config.toml` sets another `target-dir`, pass that folder as `--target-dir` below.

---

## Android (debug-signed `arm64-v8a` APK)

Note: `minSdkVersion` is 26, but Rune reports `Cx::keyboard_inset()` from `WindowInsets.Type.ime()` only on Android API 30+ (API 26–29 reports `0.0`).

### Toolchain
- **JDK 21** (not 27), e.g. `/Library/Java/JavaVirtualMachines/openjdk-21.jdk/Contents/Home`
- **Kotlin 2.4.0** (not 2.5.0 — D8 logs errors with 2.5.0)
- **Android SDK** (`~/Library/Android/sdk`) with:
  - `ndk;29.0.14206865` (NDK r29)
  - `build-tools;37.0.0`
  - `platforms;android-36`

Install missing SDK components without removing existing ones:

```sh
export JAVA_HOME=/Library/Java/JavaVirtualMachines/openjdk-21.jdk/Contents/Home
export PATH="$JAVA_HOME/bin:$PATH"
~/Library/Android/sdk/cmdline-tools/latest/bin/sdkmanager --install \
  "ndk;29.0.14206865" "build-tools;37.0.0" "platforms;android-36"
```

### Build & Run

```sh
export PATH="$HOME/.local/opt/kotlin-2.4.0/kotlinc/bin:$JAVA_HOME/bin:$HOME/.rustup/toolchains/1.100.1-aarch64-apple-darwin/bin:$HOME/.cargo/bin:$PATH"
export ANDROID_HOME="$HOME/Library/Android/sdk"
export ANDROID_NDK_HOME="$ANDROID_HOME/ndk/29.0.14206865"
export CARGO_NET_GIT_FETCH_WITH_CLI=true

cd rune-app
rune android build \
  --abi arm64-v8a \
  --features preview-id \
  --compile-sdk 36 \
  --out-dir ../.tmp/preview-builds/android
```

Install and launch on a running arm64 emulator or device:

```sh
adb install -r ../.tmp/preview-builds/android/mahcode-app-arm64-v8a.apk
adb shell am start -n dev.mahcode.native/dev.rune.RuneActivity
adb exec-out screencap -p > ../.tmp/preview-builds/android-preview.png
```

---

## macOS (ad-hoc signed `.app` and `.app.zip`)

```sh
export PATH="$HOME/.rustup/toolchains/1.100.1-aarch64-apple-darwin/bin:$HOME/.cargo/bin:$PATH"
export CARGO_NET_GIT_FETCH_WITH_CLI=true

cd rune-app
rune bundle \
  --bin mahcode-app \
  --features preview-id \
  --debug \
  --target-dir target \
  --name "mahcode Native" \
  --id dev.mahcode.native \
  --icon "$HOME/Applications/mahcode Native.app/Contents/Resources/AppIcon.icns" \
  --sign-identity - \
  --format app,app-zip \
  --out-dir ../.tmp/preview-builds/macos
```

---

## iOS Simulator (`aarch64-apple-ios-sim`)

```sh
export PATH="$HOME/.rustup/toolchains/1.100.1-aarch64-apple-darwin/bin:$HOME/.cargo/bin:$PATH"
export CARGO_NET_GIT_FETCH_WITH_CLI=true

RUNE_CHECKOUT="$(echo ~/.cargo/git/checkouts/rune-*/189d532*)"
cd rune-app
"$RUNE_CHECKOUT/scripts/ios-app" \
  --manifest-path Cargo.toml \
  --package mahcode-app \
  --bin mahcode-app \
  --features preview-id \
  --name "mahcode Native" \
  --bundle-id dev.mahcode.native \
  --target sim \
  --debug \
  --out ../.tmp/preview-builds/ios
```

Install, launch, and screenshot on a booted iOS Simulator:

```sh
xcrun simctl install booted ../.tmp/preview-builds/ios/"mahcode Native.app"
xcrun simctl launch booted dev.mahcode.native
xcrun simctl io booted screenshot ../.tmp/preview-builds/ios-preview.png
```
