import type { ReactNode } from 'react';
import { Link } from 'react-router-dom';
import { CopyText } from '../components/CopyText';
import { DOCKER_COMMAND, DOWNLOAD_LINKS, INSTALL_COMMAND } from '../content/downloadLinks';

function Row({ name, line, children }: { name: string; line: string; children: ReactNode }) {
  return (
    <div className="row">
      <div>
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
          name="Linux and macOS"
          line="mahcode and its desktop app. Linux x86_64 and arm64, Macs with Apple Silicon."
        >
          <CopyText text={INSTALL_COMMAND} command />
          <a href={DOWNLOAD_LINKS.releasesUrl}>All releases</a>
        </Row>
        <Row name="Docker" line="For a server, or to run a relay.">
          <CopyText text={DOCKER_COMMAND} command />
        </Row>
        <Row name="Mac app" line="Comes with the command above. Also on TestFlight, by invitation for now.">
          <Link to="/install#phone">How to connect it</Link>
        </Row>
        <Row name="iPhone" line="On TestFlight, by invitation for now.">
          <Link to="/install#phone">How to connect it</Link>
        </Row>
        <Row name="Android" line="No store version yet. Your agent can build it and install it over USB.">
          <Link to="/install#phone">How to install it</Link>
        </Row>
      </div>
    </div>
  );
}
