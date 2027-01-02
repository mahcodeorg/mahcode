import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { readRelease } from '../src/content/releaseDownloads.ts';

const BASE = 'https://github.com/mahcodeorg/mahcode/releases/download';
const SETUP = 'mahcode-1.9.0-x86_64-pc-windows-msvc-setup.exe';
const WIN_ZIP_2 = 'mahcode-2.0.0-x86_64-pc-windows-msvc.zip';
const APK_2 = 'mahcode-2.0.0-android-arm64.apk';

const text = (name: string) => readFileSync(new URL(`fixtures/${name}.json`, import.meta.url), 'utf8');
const fixture = (name: string): unknown => JSON.parse(text(name));
const release = (tag: unknown, ...assets: unknown[]) => ({ tag_name: tag, assets });
const asset = (name: string, url = `${BASE}/v1.9.0/${name}`, state = 'uploaded') => ({
  name,
  state,
  browser_download_url: url,
});

const NO_PACKAGES = { debian: [], fedora: [], arch: [] };
const pkg = (cpu: string, file: string) => ({ cpu, file, url: `${BASE}/v1.9.0/${file}` });

test('each distribution gets its packages by exact name, Intel/AMD first', () => {
  assert.deepEqual(readRelease(fixture('1.9.0'))?.linux, {
    debian: [pkg('Intel/AMD', 'mahcode_1.9.0_amd64.deb'), pkg('ARM', 'mahcode_1.9.0_arm64.deb')],
    fedora: [
      pkg('Intel/AMD', 'mahcode-1.9.0-1.x86_64.rpm'),
      pkg('ARM', 'mahcode-1.9.0-1.aarch64.rpm'),
    ],
    arch: [pkg('Intel/AMD', 'mahcode-1.9.0-1-x86_64.pkg.tar.zst')],
  });
});

test('a missing architecture or distribution is not offered', () => {
  assert.deepEqual(readRelease(fixture('1.9.0-some-packages'))?.linux, {
    debian: [pkg('Intel/AMD', 'mahcode_1.9.0_amd64.deb')],
    fedora: [pkg('ARM', 'mahcode-1.9.0-1.aarch64.rpm')],
    arch: [],
  });
});

test('near names are not packages', () => {
  const answer = release(
    'v1.9.0',
    asset('mahcode-1.9.0_amd64.deb'),
    asset('mahcode_1.8.0_amd64.deb'),
    asset('mahcode-1.9.0.x86_64.rpm'),
    asset('mahcode-1.9.0-1-aarch64.pkg.tar.zst'),
    asset('mahcode-1.9.0-1-x86_64.pkg.tar.zst.sig'),
  );
  assert.deepEqual(readRelease(answer)?.linux, NO_PACKAGES);
});

test('the real 1.8.0: a DMG, nothing for Windows or as a Linux package', () => {
  assert.deepEqual(readRelease(fixture('1.8.0')), {
    linux: NO_PACKAGES,
    macDmg: `${BASE}/v1.8.0/mahcode-1.8.0-arm64.dmg`,
    windowsSetup: null,
    windowsZip: null,
    androidApk: null,
  });
});

test('a full 1.9.0 has both', () => {
  const { macDmg, windowsSetup, windowsZip, androidApk } = readRelease(fixture('1.9.0'))!;
  assert.deepEqual({ macDmg, windowsSetup, windowsZip, androidApk }, {
    macDmg: `${BASE}/v1.9.0/mahcode-1.9.0-arm64.dmg`,
    windowsSetup: `${BASE}/v1.9.0/${SETUP}`,
    windowsZip: `${BASE}/v1.9.0/mahcode-1.9.0-x86_64-pc-windows-msvc.zip`,
    androidApk: null,
  });
});

test('1.9.0 before its DMG is added', () => {
  assert.deepEqual(readRelease(fixture('1.9.0-no-dmg')), {
    linux: NO_PACKAGES,
    macDmg: null,
    windowsSetup: `${BASE}/v1.9.0/${SETUP}`,
    windowsZip: `${BASE}/v1.9.0/mahcode-1.9.0-x86_64-pc-windows-msvc.zip`,
    androidApk: null,
  });
});

test('the zip alone is no Windows setup download, but is offered as windowsZip', () => {
  const answer = release('v1.9.0', asset('mahcode-1.9.0-x86_64-pc-windows-msvc.zip'));
  const parsed = readRelease(answer);
  assert.equal(parsed?.windowsSetup, null);
  assert.equal(parsed?.windowsZip, `${BASE}/v1.9.0/mahcode-1.9.0-x86_64-pc-windows-msvc.zip`);
});

test('2.0.0 release: Linux packages, Mac DMG, Windows zip only, no setup exe or APK', () => {
  const parsed = readRelease(fixture('2.0.0'));
  assert.deepEqual(parsed, {
    linux: {
      debian: [
        { cpu: 'Intel/AMD', file: 'mahcode_2.0.0_amd64.deb', url: `${BASE}/v2.0.0/mahcode_2.0.0_amd64.deb` },
        { cpu: 'ARM', file: 'mahcode_2.0.0_arm64.deb', url: `${BASE}/v2.0.0/mahcode_2.0.0_arm64.deb` },
      ],
      fedora: [
        { cpu: 'Intel/AMD', file: 'mahcode-2.0.0-1.x86_64.rpm', url: `${BASE}/v2.0.0/mahcode-2.0.0-1.x86_64.rpm` },
        { cpu: 'ARM', file: 'mahcode-2.0.0-1.aarch64.rpm', url: `${BASE}/v2.0.0/mahcode-2.0.0-1.aarch64.rpm` },
      ],
      arch: [
        { cpu: 'Intel/AMD', file: 'mahcode-2.0.0-1-x86_64.pkg.tar.zst', url: `${BASE}/v2.0.0/mahcode-2.0.0-1-x86_64.pkg.tar.zst` },
      ],
    },
    macDmg: `${BASE}/v2.0.0/mahcode-2.0.0-arm64.dmg`,
    windowsSetup: null,
    windowsZip: `${BASE}/v2.0.0/${WIN_ZIP_2}`,
    androidApk: null,
  });
});

test('2.0.0 release with optional Android APK', () => {
  const parsed = readRelease(fixture('2.0.0-with-apk'));
  assert.equal(parsed?.windowsSetup, null);
  assert.equal(parsed?.windowsZip, `${BASE}/v2.0.0/${WIN_ZIP_2}`);
  assert.equal(parsed?.androidApk, `${BASE}/v2.0.0/${APK_2}`);
});

test('androidApk rejects wrong version, prefix, domain, and half-uploaded assets', () => {
  const v2 = (name: string, url = `${BASE}/v2.0.0/${name}`, state = 'uploaded') => ({
    name,
    state,
    browser_download_url: url,
  });
  const answer = release(
    'v2.0.0',
    v2('mahcode-1.9.0-android-arm64.apk'),
    v2(`mahcode-app-2.0.0-android-arm64.apk`),
    v2(`${APK_2}.sha256`),
  );
  assert.equal(readRelease(answer)?.androidApk, null);
  assert.equal(readRelease(release('v2.0.0', v2(APK_2, 'https://example.com/app.apk')))?.androidApk, null);
  assert.equal(readRelease(release('v2.0.0', v2(APK_2, undefined, 'starter')))?.androidApk, null);
});

test("names match the release's own version exactly", () => {
  const answer = release(
    'v1.9.0',
    asset('mahcode-1.8.0-arm64.dmg'),
    asset(`${SETUP}.sha256`),
    asset('mahcode-app-1.9.0-arm64.dmg'),
  );
  assert.deepEqual(readRelease(answer), {
    linux: NO_PACKAGES,
    macDmg: null,
    windowsSetup: null,
    windowsZip: null,
    androidApk: null,
  });
});

test('only files under our releases are linked', () => {
  for (const url of [
    'https://example.com/setup.exe',
    'http://github.com/mahcodeorg/mahcode/releases/download/v1.9.0/x',
    'https://github.com/other/mahcode/releases/download/v1.9.0/x',
    `${BASE}/../../../../other/repo/x`,
    `${BASE}/%2e%2e/%2E%2E/x`,
    'javascript:alert(1)',
    'not a url',
    '',
  ]) {
    assert.equal(readRelease(release('v1.9.0', asset(SETUP, url)))?.windowsSetup, null, url);
  }
});

test('a half uploaded file is not offered', () => {
  const answer = release('v1.9.0', asset(SETUP, undefined, 'starter'));
  assert.equal(readRelease(answer)?.windowsSetup, null);
});

test('odd entries are skipped', () => {
  const answer = release('v1.9.0', null, 7, { name: 3 }, { name: 'x' }, asset(SETUP));
  assert.equal(readRelease(answer)?.windowsSetup, `${BASE}/v1.9.0/${SETUP}`);
});

test('failed and odd answers tell nothing', () => {
  assert.throws(() => fixture('malformed'));
  for (const answer of [
    fixture('rate-limit'),
    null,
    undefined,
    '',
    [],
    {},
    { tag_name: 'v1.9.0' },
    { tag_name: 'v1.9.0', assets: {} },
    release(190),
    release('1.9.0'),
    release('nightly'),
  ]) {
    assert.equal(readRelease(answer), null, JSON.stringify(answer));
  }
});
