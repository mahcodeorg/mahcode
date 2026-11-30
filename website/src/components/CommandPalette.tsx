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
  { id: 'install-agent', label: 'Install with your coding agent (daemon, relay, phone)', hint: '/install', to: '/install' },
  { id: 'download', label: 'Download mahcode (TestFlight, Android, CLI, Docker)', hint: '/download', to: '/download' },
  { id: 'relay', label: 'Deploy a relay anywhere & enroll your machine', hint: '/install#relay', to: '/install#relay' },
  { id: 'phone', label: 'Connect your phone (Android USB / iOS TestFlight)', hint: '/install#phone', to: '/install#phone' },
  { id: 'engines', label: 'Supported engines & API providers', hint: '#engines', to: '/#engines' },
  { id: 'mcp', label: 'MCP as a first-class citizen (create, wait, monitor)', hint: '#mcp', to: '/#mcp' },
  { id: 'workflow', label: 'Mid-turn steering, git worktrees, subagents & automations', hint: '#workflow', to: '/#workflow' },
  { id: 'connected', label: 'Mobile apps & Noise IK relay', hint: '#connected', to: '/#connected' },
  { id: 'footprint', label: 'Measured footprint & security defaults', hint: '#footprint', to: '/#footprint' },
  { id: 'install', label: 'Surfaces & install', hint: '#install', to: '/#install' },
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
      className="palette-backdrop"
      role="presentation"
      onClick={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div
        className="palette"
        role="dialog"
        aria-modal="true"
        aria-label="Jump to section or page"
        onKeyDown={onKeyDown}
      >
        <div className="palette__input-row">
          <Search size={16} aria-hidden="true" />
          <input
            ref={inputRef}
            type="text"
            className="palette__input"
            placeholder="Jump to section or page…"
            value={query}
            onChange={(e) => {
              setQuery(e.target.value);
              setActiveIndex(0);
            }}
          />
        </div>

        <div className="palette__list" role="listbox">
          {filtered.map((entry, idx) => (
            <button
              key={entry.id}
              type="button"
              role="option"
              aria-selected={idx === activeIndex}
              data-active={idx === activeIndex ? 'true' : 'false'}
              className="palette__item"
              onClick={() => activate(entry)}
            >
              <span className="palette__item-label">{entry.label}</span>
              <span className="palette__item-hint">{entry.hint}</span>
            </button>
          ))}
        </div>
      </div>
    </div>
  );
}
