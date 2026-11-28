import { useState } from 'react';
import { Link, useLocation } from 'react-router-dom';
import { Menu, X } from 'lucide-react';

interface SiteHeaderProps {
  onOpenPalette: () => void;
}

export function SiteHeader({ onOpenPalette }: SiteHeaderProps) {
  const [menuOpen, setMenuOpen] = useState(false);
  const location = useLocation();

  const closeMenu = () => setMenuOpen(false);

  return (
    <header className="site-header">
      <div className="container">
        <div className="nav-pill">
          <Link className="wordmark" to="/" onClick={closeMenu}>
            <span className="wordmark-mark" aria-hidden="true" />
            <span>mahcode</span>
          </Link>

          <nav className="nav-links" aria-label="Primary">
            <a className="nav-link" href="/#engines">Engines</a>
            <a className="nav-link" href="/#automations">Automations</a>
            <a className="nav-link" href="/#mobile">Mobile</a>
            <Link
              className="nav-link"
              to="/eula"
              aria-current={location.pathname === '/eula' ? 'page' : undefined}
            >
              EULA
            </Link>
            <Link
              className="nav-link"
              to="/privacy"
              aria-current={location.pathname === '/privacy' ? 'page' : undefined}
            >
              Privacy
            </Link>
          </nav>

          <div className="nav-actions">
            <button
              type="button"
              className="btn btn--cmd"
              onClick={onOpenPalette}
              aria-label="Open command palette"
            >
              ⌘K
            </button>
            <a className="btn btn--primary" href="/#install">
              Install
            </a>
            <button
              type="button"
              className="btn btn--menu"
              aria-expanded={menuOpen}
              aria-controls="mobile-nav"
              aria-label={menuOpen ? 'Close navigation menu' : 'Open navigation menu'}
              onClick={() => setMenuOpen((prev) => !prev)}
            >
              {menuOpen ? <X size={16} aria-hidden="true" /> : <Menu size={16} aria-hidden="true" />}
            </button>
          </div>
        </div>
      </div>

      {menuOpen ? (
        <nav id="mobile-nav" className="mobile-menu" aria-label="Mobile">
          <div className="mobile-menu__list">
            <a className="mobile-menu__link" href="/#engines" onClick={closeMenu}>Engines</a>
            <a className="mobile-menu__link" href="/#automations" onClick={closeMenu}>Automations</a>
            <a className="mobile-menu__link" href="/#mobile" onClick={closeMenu}>Mobile</a>
            <Link className="mobile-menu__link" to="/eula" onClick={closeMenu}>EULA</Link>
            <Link className="mobile-menu__link" to="/privacy" onClick={closeMenu}>Privacy</Link>
            <a className="mobile-menu__link" href="/#install" onClick={closeMenu}>Install</a>
          </div>
        </nav>
      ) : null}
    </header>
  );
}
