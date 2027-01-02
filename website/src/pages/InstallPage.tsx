import { Laptop, Smartphone, Waypoints } from 'lucide-react';
import { Link } from 'react-router-dom';
import { CopyText } from '../components/CopyText';
import { Icon } from '../components/Icon';
import { WindowsSection } from '../components/WindowsSection';
import { AGENT_PROMPTS, DOWNLOAD_LINKS, INSTALL_COMMAND } from '../content/downloadLinks';
import { useRelease } from '../lib/latestRelease';

export function InstallPage() {
  const release = useRelease();
  const linux = release?.linux;
  const androidApk = release?.androidApk;
  const macDmg = release?.macDmg;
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
          For Linux, and Macs with Apple Silicon. One command installs the native desktop app,
          background service and terminal app, starts the service and opens the app. On a Linux
          machine without a desktop, it installs only the background service and terminal app.
          Later, <code>mahcode update</code> updates them.
        </p>
        <CopyText text={INSTALL_COMMAND} command />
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
        <Icon of={Smartphone} size={36} />
        <h2>Your phone or another Mac</h2>
        <p>
          iPhone: the native app is on TestFlight, by invitation for now. Android: no Play Store
          version yet;{' '}
          {androidApk ? (
            <>
              download the APK from the <a href={androidApk}>latest release</a>, or have your agent
              build it from source and install it over USB.
            </>
          ) : (
            <>
              no prebuilt APK yet, so have your agent build it from source and install it over USB.
            </>
          )}{' '}
          Mac: use the <a href="#daemon">one-line command above</a> to install the service and app
          together
          {macDmg ? (
            <>
              , or download the standalone app DMG from the <a href={macDmg}>latest release</a>.
            </>
          ) : (
            <>
              ; a standalone app DMG is added to the{' '}
              <a href={DOWNLOAD_LINKS.latestReleaseUrl}>latest release</a> separately.
            </>
          )}{' '}
          To pair a phone or another Mac, run <code>mahcode relay pair</code> on your computer,
          paste the pairing link into the app, and confirm the{' '}
          <span className="nowrap">six-digit</span> code on your computer.
        </p>
        <p>Paste this into your coding agent:</p>
        <CopyText text={AGENT_PROMPTS.phone} />
        <a href={DOWNLOAD_LINKS.phoneGuideUrl}>Read the phone guide</a>
      </section>
    </div>
  );
}
