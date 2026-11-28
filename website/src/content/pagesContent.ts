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
    href?: string;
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
    status: DOWNLOAD_LINKS.macosStatus,
    statusTone: 'ready',
    description:
      'Native AppKit + WKWebView client with macOS Keychain token storage and mahcode:// deep-link pairing. Check GitHub Releases or build locally with Xcode Command Line Tools.',
    primaryAction: {
      label: 'GitHub Releases',
      href: DOWNLOAD_LINKS.releasesUrl,
    },
    secondaryAction: {
      label: 'Build locally',
      to: '/build#macos',
    },
  },
  {
    id: 'iphone',
    tag: 'iOS 15.5+ · iPhone',
    title: 'mahcode for iPhone',
    status: DOWNLOAD_LINKS.iosStatus,
    statusTone: DOWNLOAD_LINKS.iosTestFlightUrl ? 'ready' : 'soon',
    description:
      'Connects to your home or cloud daemon over the Noise IK relay with iOS Keychain credential storage and QR code pairing.',
    primaryAction: DOWNLOAD_LINKS.iosTestFlightUrl
      ? {
          label: 'Join TestFlight',
          href: DOWNLOAD_LINKS.iosTestFlightUrl,
        }
      : {
          label: 'Mobile & relay setup',
          to: '/mobile',
        },
    secondaryAction: {
      label: 'Source on GitHub',
      href: DOWNLOAD_LINKS.repoUrl,
    },
  },
  {
    id: 'android',
    tag: 'Android · Capacitor',
    title: 'mahcode for Android',
    status: DOWNLOAD_LINKS.androidStatus,
    statusTone: DOWNLOAD_LINKS.androidStoreUrl ? 'ready' : 'soon',
    description:
      'Stores tokens in Android Keystore (AES-GCM) and pairs via QR code or mahcode://pair link. Build the APK from source and install over USB with adb.',
    primaryAction: DOWNLOAD_LINKS.androidStoreUrl
      ? {
          label: 'Get on Play Store',
          href: DOWNLOAD_LINKS.androidStoreUrl,
        }
      : {
          label: 'Let your agent build it',
          to: '/build#android',
        },
    secondaryAction: {
      label: 'Mobile & relay setup',
      to: '/mobile',
    },
  },
  {
    id: 'cli',
    tag: 'Linux & macOS · Rust 2024',
    title: 'CLI & Daemon (from source)',
    status: 'Release build via ./deploy.sh',
    statusTone: 'ready',
    description:
      'Single Rust binary containing the daemon, Ratatui TUI, embedded Web UI, MCP server, and relay client/server.',
    commandLabel: 'Build & install CLI + daemon',
    command: `git clone ${DOWNLOAD_LINKS.repoUrl}.git
cd mahcode
./deploy.sh mc`,
    primaryAction: {
      label: 'Build instructions',
      to: '/build#cli',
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
    status: DOWNLOAD_LINKS.containerImage,
    statusTone: 'ready',
    description:
      'Multi-arch container image published to GitHub Container Registry. Runs either the cloud daemon or the public mahcode relay-server.',
    commandLabel: 'Pull & run container image',
    command: `docker pull ${DOWNLOAD_LINKS.containerImage}`,
    primaryAction: {
      label: 'Container package',
      href: DOWNLOAD_LINKS.containerRegistryUrl,
    },
    secondaryAction: {
      label: 'Relay setup guide',
      to: '/mobile',
    },
  },
];

export const MOBILE_STEPS = {
  deployRelayK8sLabel: '1a. Deploy the relay chart (Kubernetes)',
  deployRelayK8sCode: `umask 077
openssl rand -base64 48 | tr -d '/+=\\n' > ~/.config/mahcode/relay-enroll-token

kubectl -n mahcode create secret generic mahcode-relay-secrets \\
  --from-file=enroll-token="$HOME/.config/mahcode/relay-enroll-token"

./scripts/cloud-deploy.sh relay --no-build`,
  deployRelayStandaloneLabel: '1b. Or run the relay without Kubernetes',
  deployRelayStandaloneCode: `RELAY_ENROLL_TOKEN_FILE=/path/to/enroll-token \\
MAHCODE_TRUSTED_PROXIES=127.0.0.1/32 \\
mahcode relay-server --host 127.0.0.1 --port 8080 --data-dir /var/lib/mahcode-relay`,
  enrollMachineLabel: '1c. Enroll your machine (once per machine)',
  enrollMachineCode: `mc relay connect https://relay.example.com \\
  --enroll-token-file ~/.config/mahcode/relay-enroll-token \\
  --name "Home MacBook"

mc relay status   # should report "online"`,
  pairPhoneLabel: '3. Pair your phone from an interactive terminal',
  pairPhoneCode: `mc relay pair                     # prints QR code + mahcode://pair?... link (5m expiry)
mc relay devices                  # list paired devices
mc relay revoke <id|name-prefix>  # revoke a device immediately`,
};

export interface AgentPromptItem {
  id: string;
  tag: string;
  title: string;
  summary: string;
  prompt: string;
  manualLabel: string;
  manualStatus: string;
  manualCode: string;
}

export const BUILD_ITEMS: AgentPromptItem[] = [
  {
    id: 'android',
    tag: 'Android · USB (adb)',
    title: 'Android App',
    summary:
      'Enable Developer options and USB debugging on your phone, connect via USB, and let your coding agent build the Capacitor APK and install it with adb.',
    prompt: `Clone ${DOWNLOAD_LINKS.repoUrl}.git and build the Android app from frontend/ using Capacitor and Gradle, then install it on my phone connected over USB (adb). First verify \`adb devices\` — if no device is listed, remind me to enable Developer options and USB debugging on the phone and accept the RSA prompt. Run \`npm install && npm run build\`, \`npx cap sync android\`, \`(cd android && ./gradlew assembleDebug)\`, and install \`android/app/build/outputs/apk/debug/app-debug.apk\` with \`adb install -r\`.`,
    manualLabel: 'Manual Android USB build & install',
    manualStatus: 'frontend/README.md',
    manualCode: `git clone ${DOWNLOAD_LINKS.repoUrl}.git
cd mahcode/frontend
npm install
npm run build
npx cap sync android
(cd android && ./gradlew assembleDebug)
adb devices                     # phone listed? enable USB debugging first
adb reverse tcp:4040 tcp:4040   # optional: daemon on this computer over USB
adb install -r android/app/build/outputs/apk/debug/app-debug.apk`,
  },
  {
    id: 'macos',
    tag: 'macOS · Apple Silicon',
    title: 'macOS App',
    summary:
      'Builds the native Swift + AppKit + WKWebView wrapper around frontend/dist and installs mahcode.app into /Applications (or ~/Applications).',
    prompt: `Clone ${DOWNLOAD_LINKS.repoUrl}.git and build and install the native macOS app by running \`./scripts/macos-app.sh --install\`. Confirm the build succeeds and tell me where \`mahcode.app\` was installed.`,
    manualLabel: 'Manual macOS app build & install',
    manualStatus: 'scripts/macos-app.sh',
    manualCode: `git clone ${DOWNLOAD_LINKS.repoUrl}.git
cd mahcode
./scripts/macos-app.sh --install`,
  },
  {
    id: 'cli',
    tag: 'Linux & macOS · Rust 2024',
    title: 'CLI & Daemon',
    summary:
      'Compiles the release Rust binary, installs mahcode + your chosen shortcut alias (such as mc), and starts the background daemon.',
    prompt: `Clone ${DOWNLOAD_LINKS.repoUrl}.git and build and start the release CLI and background daemon by running \`./deploy.sh mc\`. Verify the daemon is running and healthy with \`mc server status\`.`,
    manualLabel: 'Manual CLI & daemon build',
    manualStatus: 'deploy.sh',
    manualCode: `git clone ${DOWNLOAD_LINKS.repoUrl}.git
cd mahcode
./deploy.sh mc
mc server status`,
  },
];
