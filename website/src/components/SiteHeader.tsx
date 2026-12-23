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
            <Link className="nav-link" to="/#bots">Bots</Link>
            <Link className="nav-link" to="/#workspace">Workspace</Link>
            <Link className="nav-link" to="/#mcp">MCP</Link>
            <Link className="nav-link" to="/#workflow">Workers</Link>
            <Link className="nav-link" to="/#connected">Relay</Link>
            <Link
              className="nav-link"
              to="/download"
              aria-current={location.pathname === '/download' ? 'page' : undefined}
            >
              Download
            </Link>
            <Link
              className="nav-link"
              to="/install"
              aria-current={location.pathname === '/install' ? 'page' : undefined}
            >
              Install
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
            <Link className="btn btn--primary" to="/install" onClick={closeMenu}>
              Install
            </Link>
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
            <Link className="mobile-menu__link" to="/#bots" onClick={closeMenu}>Bots</Link>
            <Link className="mobile-menu__link" to="/#workspace" onClick={closeMenu}>Workspace</Link>
            <Link className="mobile-menu__link" to="/#mcp" onClick={closeMenu}>MCP</Link>
            <Link className="mobile-menu__link" to="/#workflow" onClick={closeMenu}>Workers</Link>
            <Link className="mobile-menu__link" to="/#connected" onClick={closeMenu}>Relay</Link>
            <Link className="mobile-menu__link" to="/download" onClick={closeMenu}>Download</Link>
            <Link className="mobile-menu__link" to="/install" onClick={closeMenu}>Install</Link>
            <Link className="mobile-menu__link" to="/eula" onClick={closeMenu}>EULA</Link>
            <Link className="mobile-menu__link" to="/privacy" onClick={closeMenu}>Privacy</Link>
          </div>
        </nav>
      ) : null}
    </header>
  );
}
