import { Link } from 'react-router-dom';
import { DOWNLOAD_LINKS } from '../content/downloadLinks';
import { Brand } from './SiteHeader';

export function SiteFooter() {
  return (
    <footer className="container footer">
      <Brand />
      <nav aria-label="Footer">
        <Link to="/download">Download</Link>
        <Link to="/install">Install</Link>
        <a href={DOWNLOAD_LINKS.repoUrl}>GitHub</a>
        <a href={DOWNLOAD_LINKS.releasesUrl}>Releases</a>
        <Link to="/privacy">Privacy</Link>
        <Link to="/eula">EULA</Link>
      </nav>
    </footer>
  );
}
