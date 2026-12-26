const REPO = 'https://github.com/mahcodeorg/mahcode';

export const DOWNLOAD_LINKS = {
  repoUrl: REPO,
  releasesUrl: `${REPO}/releases`,
  latestReleaseUrl: `${REPO}/releases/latest`,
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
