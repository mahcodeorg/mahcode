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
  { id: 'download', label: 'Download mahcode (CLI, Docker, apps)', hint: '/download', to: '/download' },
  { id: 'bots', label: 'Project Bots: one bot per task, Bot Context, lossless compaction', hint: '#bots', to: '/#bots' },
  { id: 'how', label: 'How a bot works: create, chat, workers, Telegram', hint: '#how', to: '/#how' },
  { id: 'workspace', label: 'Bot workspace: sidebar, overview, Bot Context, compaction', hint: '#workspace', to: '/#workspace' },
  { id: 'telegram', label: 'Telegram notifications & swipe-reply routing', hint: '#telegram', to: '/#telegram' },
  { id: 'mcp', label: 'MCP-first control: bots, sessions, schedules, logs', hint: '#mcp', to: '/#mcp' },
  { id: 'workflow', label: 'Hierarchical work: workers in worktrees, steering, schedules', hint: '#workflow', to: '/#workflow' },
  { id: 'connected', label: 'Remote access: Noise IK relay, phone apps', hint: '#connected', to: '/#connected' },
  { id: 'install', label: 'Surfaces & install (TUI, Web UI, macOS, mobile)', hint: '#install', to: '/#install' },
  { id: 'relay', label: 'Deploy a relay anywhere & enroll your machine', hint: '/install#relay', to: '/install#relay' },
  { id: 'phone', label: 'Connect your phone (Android USB / iOS TestFlight)', hint: '/install#phone', to: '/install#phone' },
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
