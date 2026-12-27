// scripts/version.sh copies the root VERSION file into package.json. The website
// image is built from this folder alone, so this is the copy it can see.
import { version } from '../../package.json';

const REPO = 'https://github.com/mahcodeorg/mahcode';

export const DOWNLOAD_LINKS = {
  repoUrl: REPO,
  releasesUrl: `${REPO}/releases`,
  latestReleaseUrl: `${REPO}/releases/latest`,
  macDmgUrl: `${REPO}/releases/download/v${version}/mahcode-${version}-arm64.dmg`,
  installGuideUrl: `${REPO}/blob/main/docs/agents/install.md`,
  relayGuideUrl: `${REPO}/blob/main/docs/guides/relay.md`,
  phoneGuideUrl: `${REPO}/blob/main/docs/agents/phone.md`,
};

export const INSTALL_COMMAND =
  'curl -fsSL https://raw.githubusercontent.com/mahcodeorg/mahcode/main/scripts/install.sh | sh';

export const DOCKER_COMMAND = 'docker pull ghcr.io/mahcodeorg/mahcode:latest';

export const AGENT_PROMPTS = {
  daemon: `Install mahcode on this machine by following ${REPO}/blob/main/docs/agents/install.md`,
  relay: `Deploy a mahcode relay on <my server> and connect this machine to it, following ${REPO}/blob/main/docs/agents/relay.md`,
  phone: `Connect my phone to mahcode by following ${REPO}/blob/main/docs/agents/phone.md`,
};

export type LinuxChoiceId = 'arch' | 'debian' | 'fedora' | 'other';

export interface LinuxChoice {
  id: LinuxChoiceId;
  name: string;
  /** What the desktop app needs, as scripts/install.sh says it in webkit_hint(). */
  webkit?: string;
}

export const LINUX_CHOICES: readonly LinuxChoice[] = [
  { id: 'arch', name: 'Omarchy / Arch', webkit: 'sudo pacman -S webkit2gtk-4.1' },
  { id: 'debian', name: 'Debian / Ubuntu', webkit: 'sudo apt install libwebkit2gtk-4.1-0' },
  { id: 'fedora', name: 'Fedora', webkit: 'sudo dnf install webkit2gtk4.1' },
  { id: 'other', name: 'Other' },
];
