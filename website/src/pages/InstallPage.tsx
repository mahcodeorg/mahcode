import { Laptop, QrCode, Waypoints } from 'lucide-react';
import { Link } from 'react-router-dom';
import { CopyText } from '../components/CopyText';
import { Icon } from '../components/Icon';
import { WindowsSection } from '../components/WindowsSection';
import { AGENT_PROMPTS, DOWNLOAD_LINKS, INSTALL_COMMAND } from '../content/downloadLinks';
import { useRelease } from '../lib/latestRelease';

export function InstallPage() {
  const linux = useRelease()?.linux;
  const hasPackages = Object.values(linux ?? {}).some((files) => files.length > 0);
  return (
    <div className="container">
      <section className="page-head">
        <h1>Install mahcode</h1>
        <p>
          Run the commands yourself, or paste a prompt into the coding agent you already use and let
          it do the work.
        </p>
      </section>

      <section id="daemon" className="with-icon">
        <Icon of={Laptop} size={36} />
        <h2>On your computer</h2>
        <p>
          For Linux, and Macs with Apple Silicon. One command installs mahcode and its desktop app,
          starts it in the background and opens the app. Later, <code>mahcode update</code> updates
          both.
        </p>
        <CopyText text={INSTALL_COMMAND} command />
        <p>
          On Linux the app needs WebKitGTK 4.1. Without it, or without a desktop, you use mahcode in
          the browser.
        </p>
        {hasPackages && (
          <p>
            There are Linux packages too: choose Linux on the <Link to="/download">Downloads page</Link>
            . <code>mahcode update</code> doesn't update those.
          </p>
        )}
        <p>Or paste this into your coding agent:</p>
        <CopyText text={AGENT_PROMPTS.daemon} />
        <a href={DOWNLOAD_LINKS.installGuideUrl}>Read the full guide</a>
      </section>

      <WindowsSection />

      <section id="relay" className="with-icon">
        <Icon of={Waypoints} size={36} />
        <h2>A relay, if you want one</h2>
        <p>
          You only need this to reach your computer from a phone or another network. It runs on any
          small server with Docker.
        </p>
        <p>Paste this into your coding agent:</p>
        <CopyText text={AGENT_PROMPTS.relay} />
        <a href={DOWNLOAD_LINKS.relayGuideUrl}>Read the relay guide</a>
      </section>

      <section id="phone" className="with-icon">
        <Icon of={QrCode} size={36} />
        <h2>Your phone or another Mac</h2>
        <p>
          Android: your agent builds the app and installs it over USB. iPhone: the app is
          on TestFlight, by invitation for now. Mac: get the app from the{' '}
          <a href={DOWNLOAD_LINKS.latestReleaseUrl}>latest release</a>. You pair a device with a QR code and a{' '}
          <span className="nowrap">six-digit</span> code.
        </p>
        <p>Paste this into your coding agent:</p>
        <CopyText text={AGENT_PROMPTS.phone} />
        <a href={DOWNLOAD_LINKS.phoneGuideUrl}>Read the phone guide</a>
      </section>
    </div>
  );
}
