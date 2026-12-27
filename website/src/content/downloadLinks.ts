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
  /** For the release's package, where this distribution has one. */
  pkg?: { install: string; about: string };
}

export const LINUX_CHOICES: readonly LinuxChoice[] = [
  {
    id: 'arch',
    name: 'Omarchy / Arch',
    webkit: 'sudo pacman -S webkit2gtk-4.1',
    pkg: {
      install: 'sudo pacman -U',
      about: 'A package for Omarchy and Arch on Intel/AMD. It brings WebKitGTK 4.1 for the desktop app.',
    },
  },
  {
    id: 'debian',
    name: 'Debian / Ubuntu',
    webkit: 'sudo apt install libwebkit2gtk-4.1-0',
    pkg: {
      install: 'sudo apt install',
      about:
        'A package for Debian 12 or later and Ubuntu 22.04 or later. By default apt also installs WebKitGTK 4.1 for the desktop app.',
    },
  },
  {
    id: 'fedora',
    name: 'Fedora',
    webkit: 'sudo dnf install webkit2gtk4.1',
    pkg: {
      install: 'sudo dnf install',
      about: 'A package for Fedora. By default dnf also installs WebKitGTK 4.1 for the desktop app.',
    },
  },
  { id: 'other', name: 'Other' },
];
