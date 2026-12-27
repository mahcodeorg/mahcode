// Picks the files this site offers out of GitHub's answer about the latest release.
import { DOWNLOAD_LINKS } from './downloadLinks.ts';

export interface ReleaseDownloads {
  /** null: this release doesn't have the file. */
  macDmg: string | null;
  windowsSetup: string | null;
}

const ASSET_PREFIX = `${DOWNLOAD_LINKS.releasesUrl}/download/`;

function isObject(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null;
}

/** The address as the browser will follow it, if it is one of our release files. */
function releaseFileUrl(value: unknown): string | null {
  if (typeof value !== 'string') return null;
  try {
    const { href } = new URL(value);
    return href.startsWith(ASSET_PREFIX) ? href : null;
  } catch {
    return null;
  }
}

/** null: not an answer we understand, so nothing is known about the files. */
export function readRelease(answer: unknown): ReleaseDownloads | null {
  if (!isObject(answer) || typeof answer.tag_name !== 'string') return null;
  const version = /^v(\d+\.\d+\.\d+)$/.exec(answer.tag_name)?.[1];
  const { assets } = answer;
  if (!version || !Array.isArray(assets)) return null;

  const find = (name: string): string | null => {
    const asset: unknown = assets.find((a: unknown) => isObject(a) && a.name === name);
    // GitHub lists a file that is still being uploaded with another state.
    if (!isObject(asset) || (asset.state !== undefined && asset.state !== 'uploaded')) return null;
    return releaseFileUrl(asset.browser_download_url);
  };

  return {
    macDmg: find(`mahcode-${version}-arm64.dmg`),
    windowsSetup: find(`mahcode-${version}-x86_64-pc-windows-msvc-setup.exe`),
  };
}
