import { Link } from 'react-router-dom';
import icon from '../assets/icon.png';
import { DOWNLOAD_LINKS } from '../content/downloadLinks';

export function Brand() {
  return (
    <Link className="brand" to="/">
      <img src={icon} alt="" width="28" height="28" />
      mahcode
    </Link>
  );
}

export function SiteHeader() {
  return (
    <header className="container header">
      <Brand />
      <nav aria-label="Primary">
        <Link className="header__download" to="/download">
          Download
        </Link>
        <a href={DOWNLOAD_LINKS.repoUrl}>GitHub</a>
        <Link className="button" to="/install">
          Install
        </Link>
      </nav>
    </header>
  );
}
