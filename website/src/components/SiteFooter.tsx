import { Link } from 'react-router-dom';
import { DOWNLOAD_LINKS } from '../content/downloadLinks';

export function SiteFooter() {
  return (
    <footer className="site-footer">
      <div className="container">
        <p className="footer-statement">
          One Rust daemon, every coding agent, and your own encrypted relay.
        </p>

        <div className="footer-meta">
          <div className="footer-left">
            <Link className="wordmark" to="/">
              <span className="wordmark-mark" aria-hidden="true" />
              <span>mahcode</span>
            </Link>
            <span>Pure Rust 2024 · MIT OR Apache-2.0</span>
          </div>

          <nav className="footer-links" aria-label="Footer">
            <Link className="foot__link" to="/download">Download</Link>
            <Link className="foot__link" to="/mobile">Mobile</Link>
            <Link className="foot__link" to="/build">Build</Link>
            <Link className="foot__link" to="/eula">EULA</Link>
            <Link className="foot__link" to="/privacy">Privacy Policy</Link>
            <a
              className="foot__link"
              href={DOWNLOAD_LINKS.releasesUrl}
              target="_blank"
              rel="noopener noreferrer"
            >
              Releases
            </a>
            <a
              className="foot__link"
              href={DOWNLOAD_LINKS.repoUrl}
              target="_blank"
              rel="noopener noreferrer"
            >
              GitHub
            </a>
          </nav>
        </div>
      </div>
    </footer>
  );
}
