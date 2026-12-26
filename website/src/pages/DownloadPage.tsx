import { AppWindowMac, Container, Smartphone, SquareTerminal, TabletSmartphone, type LucideIcon } from 'lucide-react';
import type { ReactNode } from 'react';
import { Link } from 'react-router-dom';
import { CopyText } from '../components/CopyText';
import { Icon } from '../components/Icon';
import { DOCKER_COMMAND, DOWNLOAD_LINKS, INSTALL_COMMAND } from '../content/downloadLinks';

interface RowProps {
  icon: LucideIcon;
  name: string;
  line: string;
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
  return (
    <div className="container">
      <section className="page-head">
        <h1>Downloads</h1>
      </section>

      <div className="rows">
        <Row
          icon={SquareTerminal}
          name="Linux and macOS"
          line="mahcode itself, used in your browser. Linux x86_64 and arm64, Macs with Apple Silicon."
        >
          <CopyText text={INSTALL_COMMAND} command />
          <a href={DOWNLOAD_LINKS.releasesUrl}>All releases</a>
        </Row>
        <Row icon={Container} name="Docker" line="For a server, or to run a relay.">
          <CopyText text={DOCKER_COMMAND} command />
        </Row>
        <Row
          icon={AppWindowMac}
          name="Mac app"
          line="For Apple Silicon, macOS 13 or later. Install mahcode with the command above first."
        >
          <a href={DOWNLOAD_LINKS.latestReleaseUrl}>Get the .dmg</a>
        </Row>
        <Row icon={Smartphone} name="iPhone" line="On TestFlight, by invitation for now.">
          <Link to="/install#phone">How to connect it</Link>
        </Row>
        <Row icon={TabletSmartphone} name="Android" line="No store version yet. Your agent can build it and install it over USB.">
          <Link to="/install#phone">How to install it</Link>
        </Row>
      </div>
    </div>
  );
}
