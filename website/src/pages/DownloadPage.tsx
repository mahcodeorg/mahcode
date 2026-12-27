import { Container, Smartphone, SquareTerminal, TabletSmartphone, type LucideIcon } from 'lucide-react';
import type { ReactNode } from 'react';
import { Link } from 'react-router-dom';
import { CopyText } from '../components/CopyText';
import { DownloadChoices } from '../components/DownloadChoices';
import { Icon } from '../components/Icon';
import { DOCKER_COMMAND, DOWNLOAD_LINKS, INSTALL_COMMAND } from '../content/downloadLinks';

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
              Linux x86_64 and arm64, Macs with Apple Silicon. Installs mahcode and the desktop app,
              and <code>mahcode update</code> keeps them current.
            </>
          }
        >
          <CopyText text={INSTALL_COMMAND} command />
          <a href={DOWNLOAD_LINKS.releasesUrl}>All releases</a>
        </Row>
        <Row icon={Container} name="Docker" line="For a server, or to run a relay.">
          <CopyText text={DOCKER_COMMAND} command />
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
