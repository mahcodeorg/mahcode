export interface DownloadLinksConfig {
  repoUrl: string;
  releasesUrl: string;
  relayGuideUrl: string;
  containerImage: string;
  containerRegistryUrl: string;
  iosTestFlightUrl: string | null;
  iosStatus: string;
  androidStoreUrl: string | null;
  androidStatus: string;
  macosStatus: string;
}

export const DOWNLOAD_LINKS: DownloadLinksConfig = {
  repoUrl: 'https://github.com/mahcodeorg/mahcode',
  releasesUrl: 'https://github.com/mahcodeorg/mahcode/releases',
  relayGuideUrl: 'https://github.com/mahcodeorg/mahcode/blob/main/docs/guides/relay.md',
  containerImage: 'ghcr.io/mahcodeorg/mahcode:latest',
  containerRegistryUrl: 'https://github.com/mahcodeorg/mahcode/pkgs/container/mahcode',
  iosTestFlightUrl: null,
  iosStatus: 'TestFlight — invite only, public link coming soon',
  androidStoreUrl: null,
  androidStatus: 'Build it yourself — Play Store release coming soon',
  macosStatus: 'Build locally or check GitHub Releases',
};
