const REPO = 'https://github.com/mahcodeorg/mahcode';

export const DOWNLOAD_LINKS = {
  repoUrl: REPO,
  releasesUrl: `${REPO}/releases`,
  latestReleaseUrl: `${REPO}/releases/latest`,
  linuxPackagesGuideUrl: `${REPO}/blob/main/docs/guides/installation.md#linux-packages-deb-rpm-arch`,
  installGuideUrl: `${REPO}/blob/main/docs/agents/install.md`,
  relayGuideUrl: `${REPO}/blob/main/docs/guides/relay.md`,
  phoneGuideUrl: `${REPO}/blob/main/docs/agents/phone.md`,
};

export const INSTALL_COMMAND =
  'curl -fsSL https://raw.githubusercontent.com/mahcodeorg/mahcode/main/scripts/install.sh | sh';

export const WINDOWS_INSTALL_COMMAND =
  'irm https://raw.githubusercontent.com/mahcodeorg/mahcode/main/scripts/install.ps1 | iex';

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
  /** For the release's package, where this distribution has one. */
  pkg?: { install: string; about: string };
}

export const LINUX_CHOICES: readonly LinuxChoice[] = [
  {
    id: 'arch',
    name: 'Omarchy / Arch',
    pkg: {
      install: 'sudo pacman -U',
      about: 'A package for Omarchy and Arch on Intel/AMD. It installs the native desktop app, background service and terminal app.',
    },
  },
  {
    id: 'debian',
    name: 'Debian / Ubuntu',
    pkg: {
      install: 'sudo apt install',
      about:
        'A package for Debian 12 or later and Ubuntu 22.04 or later. It installs the native desktop app, background service and terminal app.',
    },
  },
  {
    id: 'fedora',
    name: 'Fedora',
    pkg: {
      install: 'sudo dnf install',
      about: 'A package for Fedora. It installs the native desktop app, background service and terminal app.',
    },
  },
  { id: 'other', name: 'Other' },
];
