export interface DownloadLinksConfig {
  repoUrl: string;
  releasesUrl: string;
  relayGuideUrl: string;
  agentRunbooksUrl: string;
  installRunbookUrl: string;
  relayRunbookUrl: string;
  phoneRunbookUrl: string;
  containerImage: string;
  containerRegistryUrl: string;
  testflightUrl: string | null;
  testflightStatus: string;
  androidStoreUrl: string | null;
  androidStatus: string;
}

export const DOWNLOAD_LINKS: DownloadLinksConfig = {
  repoUrl: 'https://github.com/mahcodeorg/mahcode',
  releasesUrl: 'https://github.com/mahcodeorg/mahcode/releases',
  relayGuideUrl: 'https://github.com/mahcodeorg/mahcode/blob/main/docs/guides/relay.md',
  agentRunbooksUrl: 'https://github.com/mahcodeorg/mahcode/blob/main/docs/agents/README.md',
  installRunbookUrl: 'https://github.com/mahcodeorg/mahcode/blob/main/docs/agents/install.md',
  relayRunbookUrl: 'https://github.com/mahcodeorg/mahcode/blob/main/docs/agents/relay.md',
  phoneRunbookUrl: 'https://github.com/mahcodeorg/mahcode/blob/main/docs/agents/phone.md',
  containerImage: 'ghcr.io/mahcodeorg/mahcode:latest',
  containerRegistryUrl: 'https://github.com/mahcodeorg/mahcode/pkgs/container/mahcode',
  testflightUrl: null,
  testflightStatus: 'TestFlight · invite link coming soon',
  androidStoreUrl: null,
  androidStatus: 'Your agent builds & installs it over USB — Play Store coming soon',
};
