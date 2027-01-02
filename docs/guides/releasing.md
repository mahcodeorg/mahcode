# Releasing mahcode

Releases are built, tested and published by `.github/workflows/release.yml`. Nothing is published
unless Linux, macOS and Windows all build and pass their tests.

## Make a test run

**Actions → release → Run workflow**, leave the choice at **test**. Or:

```bash
gh workflow run release.yml --ref <branch>
```

It does everything except publishing: no tag, release, container push or version change. Download
the files from the run's `publish-files` artifact (kept 3 days).

## Version numbers

mahcode follows [semver](https://semver.org). One number covers the server and all apps. Count from
the **last released** version and take the highest rule that applies:

- **major:** something people have or use stops working or is replaced: an app is swapped for another
  one, a command, API route, config key, stored data or a supported system is removed or changes
  incompatibly.
- **minor:** a new feature, everything old keeps working.
- **patch:** only fixes.

**Every test build carries a new version number, never one that is already released or already with testers.**
Before the first test build after a release, raise `VERSION` by the rules above. Before every further
test build, raise it again by at least a patch: 2.0.0, then 2.0.1, then 2.0.2. Take the higher step when
the rules above ask for one, counted from the last released version. Each time run
`./scripts/version.sh sync` and commit it to `main`; leave `BUILD_NUMBER` alone. Test builds use dotted
build numbers that only grow, for example 2.0.0 (21.3) and 2.0.1 (21.4): Apple does not accept suffixes
such as `-beta.1`. The public release then takes the number in `VERSION` (`current`).

## Release

Either way:

- **Button:** **Actions → release → Run workflow** on `main`, choose **current** when `VERSION` was
  already raised for this release, otherwise **patch**, **minor** or **major**
  (`gh workflow run release.yml --ref main -f release=current`). A version that is not released yet
  cannot be skipped. The `ci` workflow of the
  newest `main` commit must have passed. The run makes the version commit, tests and builds that
  exact commit, and pushes it and its tag only after everything passed.
- **From a checkout:** `./scripts/release.sh [minor|patch|major|current]` commits, tags and pushes; the
  `v*` tag starts the same checks and publishing.

What happens, in order:

1. Tests and builds on all systems (the daemon; the app for macOS and Linux). Each built program is started with an empty data folder and asked
   for `--version` and `/api/health`; the Windows installer and the Linux packages
   are installed, upgraded and removed.
2. The files are checked against the list in `scripts/release-assets.sh`, and `SHA256SUMS` is written.
3. A **draft** release gets every file, and its asset list is compared with the local one.
4. (Button) The version commit and tag are pushed. If `main` moved during the run, `main` gets a
   merge of the version commit; the tag stays on the tested commit. Then `ci` and `images` are
   started on `main`.
5. The release becomes public and **latest**, and the `vX.Y.Z` container images are tagged.

The website reads GitHub's latest release by itself; there is no website step here.

**The Linux app** is required: `mahcode-gui-<version>-<target>.tar.gz` for x86_64 and arm64, built
by `./scripts/rune-app-build.sh linux --final --release` in Debian 12. Installed 1.12.0 copies
download exactly these names with `mahcode update`.

**Optional files.** The DMG, the APK and the Linux packages do not block a release. When one fails or
is skipped, the run shows a "Release file missing" warning and the release goes out without it. The
website's Mac link points at the DMG, so add it by hand if the run made none. The APK is always added
by hand.

## The notarized DMG

The `dmg` job runs when the repository has a GitHub environment named `apple-release`, and builds the
image when that environment has all of these secrets (the maintainer who owns the certificate adds
them in GitHub; never put them into a file, commit or chat):

| Secret | Contents |
|---|---|
| `APPLE_DEVELOPER_ID_CERT_P12_BASE64` | "Developer ID Application" certificate with its private key, `.p12`, base64 |
| `APPLE_DEVELOPER_ID_CERT_PASSWORD` | password of that `.p12` |
| `APPLE_NOTARY_KEY_P8_BASE64` | App Store Connect API key, `.p8`, base64 |
| `APPLE_NOTARY_KEY_ID` | its key ID |
| `APPLE_NOTARY_ISSUER_ID` | the issuer ID |

If the environment limits which refs may use it, allow both `main` (the button runs there) and `v*`
tags. If it requires an approval, the release waits for it; rejecting it releases without the DMG.

Without the secrets, build and add it from a Mac after the release:

```bash
git checkout vX.Y.Z
# APPLE_SIGN_IDENTITY and the APPLE_NOTARY_* variables: see the script's --help
./scripts/rune-app-build.sh macos --final --release --out "$PWD/target/rune-app"
./scripts/release-add-dmg.sh target/rune-app/macos/mahcode-X.Y.Z-arm64.dmg
```

## The Android APK

No job builds it: the permanent signing key is not on GitHub. After the release, on the computer
that has the key:

```bash
git checkout vX.Y.Z
# RUNE_ANDROID_KEYSTORE, RUNE_ANDROID_STORE_PASS, RUNE_ANDROID_KEY_ALIAS, RUNE_ANDROID_KEY_PASS:
# see the script's --help. Without them the APK gets a debug key and is refused below.
./scripts/rune-app-build.sh android --final --release --out "$PWD/target/rune-app"
./scripts/release-add-file.sh target/rune-app/android/mahcode-X.Y.Z-android-arm64.apk
```

`release-add-file.sh` uploads the APK and adds its line to `SHA256SUMS`. Before that it refuses an
APK that is unsigned, signed with a debug key, not `dev.mahcode.app`, or of another version than its
name says. It needs `apksigner` and `aapt2` of the Android build tools (on `PATH` or under
`ANDROID_HOME`) and a JDK for `apksigner`, and stops when they are missing.

Always sign with the same key: Android refuses to update an app that is signed with another one.

## When a job fails

Nothing public exists until the last step. Open the run, read the failed job, then:

| Failure | Do |
|---|---|
| A runner problem (for example "not acquired by Runner"), a download, a test you know is flaky | **Re-run failed jobs**. It continues where it stopped, also after a partly done publish. Note the flaky test in an issue. |
| A real test or build failure | Fix it on `main`. **Button:** start a new release (no tag was pushed). **Tag:** delete the tag (`git push origin :vX.Y.Z; git tag -d vX.Y.Z`), then release again. |
| "main is not green" | Wait for `ci` on `main`, or fix it. |
| "VERSION on main changed" / "does not merge into main" | Someone changed the version during the run. Start a new release. |
| "could not push main and tag" | Read git's message above it. A branch protection rule or ruleset that forbids pushes by GitHub Actions would cause this; do not work around it, decide whether to allow it. |
| Publishing failed after the push (tag exists, release is a draft) | **Re-run failed jobs**. Do not press the button again: that would make the next version. |
| `images-tag` or the `ci` / `images` start failed | The release is public. **Re-run failed jobs**. |

To run one job again (and the jobs that depend on it) instead of all failed ones:

```bash
gh run view <run id> --json jobs --jq '.jobs[] | "\(.databaseId) \(.conclusion) \(.name)"'
gh run rerun --job <databaseId>
```

This is also the way to repeat a failed DMG or package job: they do not make the run fail, so
**Re-run failed jobs** may not include them. Do it before the release is public; publishing does not
add files to a release that already is.

A leftover draft release is replaced by the next attempt for the same version; you may also delete it.

Only one publishing run works at a time; a second waits, and a third replaces the waiting one.

**Known flaky tests** (seen failing now and then, not caused by the change under test):
`telegram::tests_chat::files_in::an_album_is_one_message` (Windows),
`pair_then_http_ws_and_revoke_through_relay` (Windows, a reset connection),
`a_request_survives_a_restart`, `unreachable_telegram_never_leaks_the_url` and
`switching_off_or_unlinking_ends_the_buttons` (Telegram) and `ensure_daemon_running_errors_after_timeout`
(under heavy load). Nothing retries tests automatically.

## Still manual

- TestFlight uploads (`./scripts/rune-app-build.sh ios --final --release`, then upload the `.ipa`).
- The Android APK ([above](#the-android-apk)).
- The DMG while `apple-release` has no secrets.
- The AUR recipe (`./scripts/package-linux.sh aur`), not published yet.
- Windows files are not signed.
- Release notes are generated from the commits; edit them on GitHub if needed.

## Changing the file list

The names in `scripts/release-assets.sh` are what `mahcode update`, `install.sh`, `install.ps1` and
the website download; do not rename them. Add a new download there as optional, upload it from its job
as an artifact named `release-<something>`, and add the job to `needs` of `assemble`.

The scripts behind publishing are tested with a fake `gh` by `./scripts/test-release-scripts.sh`
(part of `ci`).
