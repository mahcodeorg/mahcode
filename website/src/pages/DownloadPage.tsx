import {
  Container,
  Download,
  Smartphone,
  SquareTerminal,
  TabletSmartphone,
  type LucideIcon,
} from 'lucide-react';
import type { ReactNode } from 'react';
import { Link } from 'react-router-dom';
import { CopyText } from '../components/CopyText';
import { DownloadChoices } from '../components/DownloadChoices';
import { Icon } from '../components/Icon';
import { DOCKER_COMMAND, DOWNLOAD_LINKS, INSTALL_COMMAND } from '../content/downloadLinks';
import { useRelease } from '../lib/latestRelease';

interface RowProps {
  icon: LucideIcon;
  name: string;
  line: ReactNode;
  children: ReactNode;
}

function Row({ icon, name, line, children }: RowProps) {
  return (
    <div className="row">
      <div className="with-icon">
        <Icon of={icon} size={36} />
        <h2>{name}</h2>
        <p>{line}</p>
      </div>
      <div className="row__action">{children}</div>
    </div>
  );
}

export function DownloadPage() {
  const androidApk = useRelease()?.androidApk;
  return (
    <div className="container">
      <section className="page-head">
        <h1>Downloads</h1>
      </section>

      <DownloadChoices />

      <div className="rows">
        <Row
          icon={SquareTerminal}
          name="One command"
          line={
            <>
              Linux x86_64 and arm64, and Apple Silicon Macs: native desktop app, background service
              and terminal app (service and terminal only on Linux servers without a desktop).{' '}
              <code>mahcode update</code> keeps them current.
            </>
          }
        >
          <CopyText text={INSTALL_COMMAND} command />
          <a href={DOWNLOAD_LINKS.releasesUrl}>All releases</a>
        </Row>
        <Row icon={Container} name="Docker" line="For a server, or to run a relay.">
          <CopyText text={DOCKER_COMMAND} command />
        </Row>
        <Row icon={Smartphone} name="iPhone" line="Native app on TestFlight, by invitation for now.">
          <Link to="/install#phone">How to connect it</Link>
        </Row>
        <Row
          icon={TabletSmartphone}
          name="Android"
          line={
            androidApk
              ? 'No Play Store version yet. Download the APK from the latest release, or build it from source.'
              : 'No Play Store version or prebuilt APK yet. Your agent can build it from source and install it over USB.'
          }
        >
          {androidApk && (
            <a className="download__button" href={androidApk}>
              <Icon of={Download} size={20} />
              Download Android APK
            </a>
          )}
          <Link to="/install#phone">How to install it</Link>
        </Row>
      </div>
    </div>
  );
}
