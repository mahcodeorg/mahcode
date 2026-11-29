import { DOWNLOAD_LINKS } from './downloadLinks';

export interface DownloadCardItem {
  id: string;
  tag: string;
  title: string;
  status: string;
  statusTone: 'ready' | 'soon';
  description: string;
  commandLabel?: string;
  command?: string;
  primaryAction: {
    label: string;
    to?: string;
    href?: string | null;
    disabledLabel?: string;
  };
  secondaryAction?: {
    label: string;
    to?: string;
    href?: string;
  };
}

export const DOWNLOAD_CARDS: DownloadCardItem[] = [
  {
    id: 'macos',
    tag: 'macOS · Apple Silicon',
    title: 'mahcode for macOS',
    status: DOWNLOAD_LINKS.testflightStatus,
    statusTone: DOWNLOAD_LINKS.testflightUrl ? 'ready' : 'soon',
    description:
      'Native macOS client on TestFlight — just install, nothing to build. Stores tokens in macOS Keychain and connects to your local or relayed daemons.',
    primaryAction: DOWNLOAD_LINKS.testflightUrl
      ? {
          label: 'Install via TestFlight',
          href: DOWNLOAD_LINKS.testflightUrl,
        }
      : {
          label: DOWNLOAD_LINKS.testflightStatus,
          href: null,
          disabledLabel: DOWNLOAD_LINKS.testflightStatus,
        },
    secondaryAction: {
      label: 'Connect via agent',
      to: '/install#phone',
    },
  },
  {
    id: 'iphone',
    tag: 'iOS 15.5+ · iPhone',
    title: 'mahcode for iPhone',
    status: DOWNLOAD_LINKS.testflightStatus,
    statusTone: DOWNLOAD_LINKS.testflightUrl ? 'ready' : 'soon',
    description:
      'Distributed on TestFlight — just install, nothing to build. Pairs via QR code or mahcode://pair link with iOS Keychain storage.',
    primaryAction: DOWNLOAD_LINKS.testflightUrl
      ? {
          label: 'Install via TestFlight',
          href: DOWNLOAD_LINKS.testflightUrl,
        }
      : {
          label: DOWNLOAD_LINKS.testflightStatus,
          href: null,
          disabledLabel: DOWNLOAD_LINKS.testflightStatus,
        },
    secondaryAction: {
      label: 'Connect via agent',
      to: '/install#phone',
    },
  },
  {
    id: 'android',
    tag: 'Android · USB (adb)',
    title: 'mahcode for Android',
    status: DOWNLOAD_LINKS.androidStatus,
    statusTone: DOWNLOAD_LINKS.androidStoreUrl ? 'ready' : 'soon',
    description:
      'Stores keys in Android Keystore (AES-GCM) and pairs via QR code. Paste one prompt into your coding agent to build the APK and install it over USB.',
    primaryAction: DOWNLOAD_LINKS.androidStoreUrl
      ? {
          label: 'Get on Play Store',
          href: DOWNLOAD_LINKS.androidStoreUrl,
        }
      : {
          label: 'Install with your agent',
          to: '/install#phone',
        },
    secondaryAction: {
      label: 'Phone runbook',
      href: DOWNLOAD_LINKS.phoneRunbookUrl,
    },
  },
  {
    id: 'cli',
    tag: 'Linux & macOS · Rust 2024',
    title: 'CLI & Daemon (v1.1.0)',
    status: 'Prebuilt binary or agent-installed',
    statusTone: 'ready',
    description:
      'Single Rust binary containing the daemon, Ratatui TUI, embedded Web UI, MCP server, and Noise IK relay. Install via verified release tarball or paste the runbook into your agent.',
    commandLabel: 'One-line verified installer',
    command: 'curl -fsSL https://raw.githubusercontent.com/mahcodeorg/mahcode/main/scripts/install.sh | sh',
    primaryAction: {
      label: 'Agent-first install',
      to: '/install#daemon',
    },
    secondaryAction: {
      label: 'GitHub Releases',
      href: DOWNLOAD_LINKS.releasesUrl,
    },
  },
  {
    id: 'docker',
    tag: 'linux/amd64 · linux/arm64',
    title: 'Docker Image',
    status: 'ghcr.io/mahcodeorg/mahcode',
    statusTone: 'ready',
    description:
      'Multi-arch container image on GitHub Container Registry. Runs the cloud daemon or the public relay on any VPS, home server, container host, or Kubernetes.',
    commandLabel: 'Pull container image',
    command: `docker pull ${DOWNLOAD_LINKS.containerImage}`,
    primaryAction: {
      label: 'Container package',
      href: DOWNLOAD_LINKS.containerRegistryUrl,
    },
    secondaryAction: {
      label: 'Deploy relay with agent',
      to: '/install#relay',
    },
  },
];

export interface AgentPromptStep {
  id: string;
  stepNumber: string;
  tag: string;
  title: string;
  subtitle: string;
  prompt: string;
  runbookLabel: string;
  runbookUrl: string;
}

export const INSTALL_JOURNEY_STEPS: AgentPromptStep[] = [
  {
    id: 'daemon',
    stepNumber: '01',
    tag: 'Step 01 · Local Machine',
    title: 'Install mahcode',
    subtitle:
      'Builds or installs the Rust daemon, CLI, Ratatui TUI, and embedded Web UI on your Mac or Linux machine.',
    prompt: `Install mahcode on this machine by following ${DOWNLOAD_LINKS.installRunbookUrl}`,
    runbookLabel: 'Prefer doing it yourself? Read the runbook',
    runbookUrl: DOWNLOAD_LINKS.installRunbookUrl,
  },
  {
    id: 'relay',
    stepNumber: '02',
    tag: 'Step 02 · Anywhere You Host',
    title: 'Deploy a relay',
    subtitle:
      'Deploy it anywhere — any VPS with Docker, a home server, any container host, or Kubernetes. Your daemon dials out over WSS with zero open ports.',
    prompt: `Deploy a mahcode relay by following ${DOWNLOAD_LINKS.relayRunbookUrl} — deploy it on <my server / VPS / cloud> and enroll this machine`,
    runbookLabel: 'Prefer doing it yourself? Read the runbook',
    runbookUrl: DOWNLOAD_LINKS.relayRunbookUrl,
  },
  {
    id: 'phone',
    stepNumber: '03',
    tag: 'Step 03 · Phone & Mac Apps',
    title: 'Connect my phone',
    subtitle:
      'Android: your agent builds the APK and installs it over USB. iPhone & macOS: install from TestFlight, then pair with a QR code and 6-digit confirmation.',
    prompt: `Connect my phone to mahcode by following ${DOWNLOAD_LINKS.phoneRunbookUrl}`,
    runbookLabel: 'Prefer doing it yourself? Read the runbook',
    runbookUrl: DOWNLOAD_LINKS.phoneRunbookUrl,
  },
];
