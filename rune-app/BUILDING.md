# Building `mahcode-app`

Preview builds use the `preview-id` Cargo feature (or compile-time `MAHCODE_APP_ID` / `MAHCODE_APP_NAME` environment variables) so they live beside existing `mahcode-app` / `dev.mahcode.app` installs without touching their state or keychain entries:

- **Default dev build:** state dir `~/.local/state/mahcode-app`, keychain service `com.mahcode.app.server-token`, app id `mahcode-app`.
- **Preview build (`--features preview-id`):** state dir `~/.local/state/dev.mahcode.native` (or `files_dir()/dev.mahcode.native` on Android), keychain service `dev.mahcode.native.server-token`, bundle / application id `dev.mahcode.native`, display name `mahcode Native`.

The constants are in [`src/model/app_id.rs`](src/model/app_id.rs).

**Later, when this app replaces today's mahcode apps:** the id becomes `dev.mahcode.app` and the name `mahcode`. That is one argument of the build script, `--final`. That id keeps the dev build's state folder and keychain service, so desktop users of the dev build keep their servers and tokens. Until the switch is decided, never hand out or install a `--final` build: it would replace their current app.

---

## The build script

From the repository root:

```sh
./scripts/rune-app-build.sh linux   --release   # .tar.gz for this machine's architecture
./scripts/rune-app-build.sh macos   --release   # .app and .zip
./scripts/rune-app-build.sh ios-sim --release   # Simulator .app and its zip
./scripts/rune-app-build.sh ios     --release   # signed .ipa (needs a profile, see below)
./scripts/rune-app-build.sh ios --release --no-sign   # unsigned .app, to check the build only
./scripts/rune-app-build.sh android --release   # arm64-v8a .apk
```

`--preview` is the default, `--final` builds under the final identity. Without `--release` the build is a debug build and the file names end in `-debug`. Files go to `<cargo target dir>/rune-app/<platform>/`, or `--out <dir>/<platform>/`. `identity` prints id, name, version and build number without building.

| Platform | Preview file | Final file |
| --- | --- | --- |
| Linux x86_64 / arm64 | `mahcode-native-<v>-<target>.tar.gz` | `mahcode-gui-<v>-<target>.tar.gz` |
| macOS arm64 | `mahcode-native-<v>-aarch64-apple-darwin.zip` (`…-arm64.dmg` when notarized) | `mahcode-app-<v>-aarch64-apple-darwin.zip` (`mahcode-<v>-arm64.dmg`) |
| iOS Simulator | `mahcode-native-<v>-ios-sim.zip` | `mahcode-<v>-ios-sim.zip` |
| iPhone | `mahcode-native-<v>-ios.ipa` | `mahcode-<v>-ios.ipa` |
| Android arm64 | `mahcode-native-<v>-android-arm64.apk` | `mahcode-<v>-android-arm64.apk` |

Where things come from:

- name and id: `src/model/app_id.rs` (tests keep `Cargo.toml` metadata and `AndroidManifest.xml` in step);
- version and build number: the root `VERSION` and `BUILD_NUMBER` (`./scripts/version.sh sync` writes them into `Cargo.toml`, `Cargo.lock` and `AndroidManifest.xml`);
- icons: drawn from `macos/AppIcon.svg` on every build. The Android **preview** APK has none: `native` in its id is a Java keyword, and resources would need an `R.java` in that package;
- Rune: the revision in `Cargo.toml`.

The Linux archive holds one folder with the program, named `mahcode-gui`, and `mahcode.png`. `mahcode update`, `install.sh` and the Linux packages depend on these names; do not change them. Releases build it in Debian 12, so that it runs with glibc 2.34 or later.

Windows is not in the script yet.

## Tools

The script checks them first and names what is missing.

- **All:** Rust `1.100.1`, Python 3, `rsvg-convert`, `magick` or `sips`.
- **Linux:** a C compiler and binutils. Nothing else is linked: the app loads its window, font and graphics libraries when it starts (below).
- **macOS and Android:** `rune-cli` of the pinned revision:
  `cargo install --locked --git https://github.com/anomalyco/rune --rev <rev from Cargo.toml> rune-cli`
- **macOS:** Xcode command line tools.
- **iOS:** Xcode, `rustup target add aarch64-apple-ios-sim` (device: `aarch64-apple-ios`).
- **Android:** `rustup target add aarch64-linux-android`, **JDK 21** (not 27), **Kotlin 2.4.0** (not 2.5.0: D8 logs errors with it; `~/.local/opt/kotlin-2.4.0` is found by itself), and in the SDK `ndk;29.0.14206865`, `build-tools;37.0.0`, `platforms;android-36`:

  ```sh
  "$ANDROID_HOME/cmdline-tools/latest/bin/sdkmanager" --install \
    "ndk;29.0.14206865" "build-tools;37.0.0" "platforms;android-36"
  ```

## Signing

Only from the environment; the values are blanked out of the build output.

- **macOS:** ad-hoc unless `APPLE_SIGN_IDENTITY` is set. With `APPLE_NOTARY_PROFILE` (or `APPLE_NOTARY_KEY`, `…_KEY_ID`, `…_ISSUER_ID`) as well, the script **sends the build to Apple** for notarization and makes a `.dmg`.
- **iPhone:** `APPLE_SIGN_IDENTITY` and `APPLE_PROVISIONING_PROFILE` (path of the `.mobileprovision`). Without both the script stops, unless `--no-sign` is given: that .app cannot be installed. A wildcard `keychain-access-groups` of the profile is not copied into the app. Nothing is uploaded.
- **Android:** the debug key unless `RUNE_ANDROID_KEYSTORE`, `RUNE_ANDROID_STORE_PASS`, `RUNE_ANDROID_KEY_ALIAS` (and `RUNE_ANDROID_KEY_PASS`) are set.

The device build adds what App Store Connect requires before it signs: `Assets.car` from a 1024x1024 icon without alpha, the Info.plist keys Xcode would write (platform, SDK and Xcode versions of the Xcode in use, export compliance, local network text) and `PrivacyInfo.xcprivacy`.

## Trying a build

```sh
# Android, on a running arm64 emulator or device
adb install -r <out>/android/mahcode-native-<v>-android-arm64.apk
adb shell am start -n dev.mahcode.native/dev.rune.RuneActivity
adb exec-out screencap -p > android-preview.png

# iOS, on a booted Simulator
xcrun simctl install booted "<out>/ios-sim/mahcode Native.app"
xcrun simctl launch booted dev.mahcode.native
xcrun simctl io booted screenshot ios-preview.png
```

Android: `minSdkVersion` is 26, but Rune reports `Cx::keyboard_inset()` from `WindowInsets.Type.ime()` only on Android API 30+ (API 26–29 reports `0.0`).

## Check on GitHub

`.github/workflows/rune-app.yml` runs when `rune-app/` or the build files change: format, clippy, tests, naming and versions on Linux, and a compile check for Android. It is not part of the main CI and nothing requires it. macOS and iOS Simulator builds run there only when started by hand.
