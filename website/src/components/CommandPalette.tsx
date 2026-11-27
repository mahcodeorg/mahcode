import { useEffect, useRef, useState } from 'react';
import { useNavigate } from 'react-router-dom';
import { Search } from 'lucide-react';

interface PaletteEntry {
  id: string;
  label: string;
  hint: string;
  to: string;
}

const PALETTE_ENTRIES: PaletteEntry[] = [
  { id: 'mcp', label: 'MCP-first session control', hint: '#mcp', to: '/#mcp' },
  { id: 'engines', label: 'External engines (Claude Code, Codex, Antigravity)', hint: '#engines', to: '/#engines' },
  { id: 'harness', label: 'Native Rust harness & tools', hint: '#harness', to: '/#harness' },
  { id: 'providers', label: 'Models & providers', hint: '#providers', to: '/#providers' },
  { id: 'clients', label: 'Clients (TUI, Web, macOS, iOS, Android)', hint: '#clients', to: '/#clients' },
  { id: 'relay', label: 'Noise-encrypted remote relay', hint: '#relay', to: '/#relay' },
  { id: 'workbench', label: 'Automations, Browser Control & Security', hint: '#workbench', to: '/#workbench' },
  { id: 'arch', label: 'Workspace crate architecture', hint: '#architecture', to: '/#architecture' },
  { id: 'install', label: 'Install & daemon service', hint: '#install', to: '/#install' },
  { id: 'eula', label: 'End User License Agreement (EULA)', hint: '/eula', to: '/eula' },
  { id: 'privacy', label: 'Privacy Policy', hint: '/privacy', to: '/privacy' },
];

interface CommandPaletteProps {
  open: boolean;
  onClose: () => void;
}

export function CommandPalette({ open, onClose }: CommandPaletteProps) {
  const [query, setQuery] = useState('');
  const [activeIndex, setActiveIndex] = useState(0);
  const inputRef = useRef<HTMLInputElement>(null);
  const navigate = useNavigate();

  const filtered = PALETTE_ENTRIES.filter((entry) =>
    `${entry.label} ${entry.hint}`.toLowerCase().includes(query.trim().toLowerCase()),
  );

  useEffect(() => {
    if (!open) {
      setQuery('');
      setActiveIndex(0);
      return;
    }
    const id = window.requestAnimationFrame(() => inputRef.current?.focus());
    return () => window.cancelAnimationFrame(id);
  }, [open]);

  if (!open) return null;

  const activate = (entry: PaletteEntry) => {
    onClose();
    if (entry.to.startsWith('/#')) {
      const hash = entry.to.slice(1);
      navigate('/');
      window.setTimeout(() => {
        document.querySelector(hash)?.scrollIntoView({ behavior: 'smooth' });
      }, 20);
    } else {
      navigate(entry.to);
    }
  };

  const onKeyDown = (e: React.KeyboardEvent) => {
    if (e.key === 'Escape') {
      e.preventDefault();
      onClose();
    } else if (e.key === 'ArrowDown') {
      e.preventDefault();
      setActiveIndex((prev) => (filtered.length ? (prev + 1) % filtered.length : 0));
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      setActiveIndex((prev) =>
        filtered.length ? (prev - 1 + filtered.length) % filtered.length : 0,
      );
    } else if (e.key === 'Enter' && filtered[activeIndex]) {
      e.preventDefault();
      activate(filtered[activeIndex]);
    }
  };

  return (
    <div
      className="cmdk-backdrop"
      role="presentation"
      onClick={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div
        className="cmdk-dialog"
        role="dialog"
        aria-modal="true"
        aria-label="Jump to section or page"
        onKeyDown={onKeyDown}
      >
        <div className="cmdk-input-wrap">
          <Search size={16} aria-hidden="true" />
          <input
            ref={inputRef}
            className="cmdk-input"
            type="text"
            value={query}
            onChange={(e) => {
              setQuery(e.target.value);
              setActiveIndex(0);
            }}
            placeholder="Jump to MCP, engines, relay, EULA…"
            aria-label="Filter sections and pages"
          />
        </div>
        <ul className="cmdk-list" role="listbox">
          {filtered.length === 0 ? (
            <li className="cmdk-item">No matching sections.</li>
          ) : (
            filtered.map((entry, idx) => (
              <li key={entry.id}>
                <button
                  type="button"
                  className="cmdk-item"
                  data-active={idx === activeIndex}
                  onMouseEnter={() => setActiveIndex(idx)}
                  onClick={() => activate(entry)}
                >
                  <span>{entry.label}</span>
                  <span className="cmdk-item__hint">{entry.hint}</span>
                </button>
              </li>
            ))
          )}
        </ul>
      </div>
    </div>
  );
}
