import { useState } from 'react';
import { COMMAND_CATALOG } from '../../lib/commands';
import { Sheet } from '../ui/Sheet';
import { Button, inputClass } from '../ui/primitives';

const MOD = typeof navigator !== 'undefined' && /Mac|iPhone|iPad/.test(navigator.platform) ? '⌘' : 'Ctrl';

const SHORTCUTS: [string, string][] = [
  ['Enter', 'Send message (steers while running)'],
  ['Shift+Enter', 'New line'],
  ['/', 'Open command suggestions'],
  ['↑ / ↓', 'Move through suggestions'],
  ['Tab', 'Complete the highlighted command'],
  ['Esc', 'Close suggestions or popovers'],
  [`${MOD}+I`, 'Toggle session telemetry'],
];

export function HelpSheet({ onClose }: { onClose: () => void }) {
  return (
    <Sheet title="Help" onClose={onClose}>
      <h3 className="mb-2 text-[11px] font-semibold uppercase tracking-wide text-faint">Keyboard</h3>
      <dl className="mb-5 grid grid-cols-[auto_1fr] gap-x-4 gap-y-1.5 text-sm">
        {SHORTCUTS.map(([key, action]) => (
          <div key={key} className="contents">
            <dt>
              <kbd className="rounded border border-border bg-raised px-1.5 py-0.5 font-mono text-[12px]">{key}</kbd>
            </dt>
            <dd className="text-muted">{action}</dd>
          </div>
        ))}
      </dl>
      <h3 className="mb-2 text-[11px] font-semibold uppercase tracking-wide text-faint">Slash commands</h3>
      <dl className="grid grid-cols-[auto_1fr] gap-x-4 gap-y-1.5 text-sm">
        {COMMAND_CATALOG.map((s) => (
          <div key={s.command} className="contents">
            <dt className="font-mono text-[13px] text-fg">
              {s.command}
              {s.prefillOnEnter && <span className="text-faint"> on|off</span>}
              {s.command === '/rename' && <span className="text-faint"> [title]</span>}
            </dt>
            <dd className="text-muted">
              {s.description}
              {s.aliases.length > 0 && <span className="font-mono text-[12px] text-faint"> · {s.aliases.join(' ')}</span>}
            </dd>
          </div>
        ))}
      </dl>
    </Sheet>
  );
}

export function RenameSheet({
  initial,
  onClose,
  onRename,
}: {
  initial: string;
  onClose: () => void;
  onRename: (title: string) => Promise<void>;
}) {
  const [title, setTitle] = useState(initial);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const submit = () => {
    const next = title.trim();
    if (!next || busy) return;
    setBusy(true);
    onRename(next)
      .then(onClose)
      .catch((e: Error) => {
        setError(e.message);
        setBusy(false);
      });
  };
  return (
    <Sheet
      title="Rename session"
      onClose={onClose}
      footer={
        <div className="flex justify-end gap-2">
          <Button variant="ghost" onClick={onClose}>
            Cancel
          </Button>
          <Button variant="primary" onClick={submit} disabled={!title.trim() || busy}>
            Rename
          </Button>
        </div>
      }
    >
      <input
        autoFocus
        value={title}
        onChange={(e) => setTitle(e.target.value)}
        onKeyDown={(e) => e.key === 'Enter' && submit()}
        onFocus={(e) => e.currentTarget.select()}
        aria-label="Session title"
        className={inputClass}
      />
      {error && <p className="mt-2 text-sm text-danger">{error}</p>}
    </Sheet>
  );
}

export function DeleteSheet({
  title,
  onClose,
  onDelete,
}: {
  title: string;
  onClose: () => void;
  onDelete: () => Promise<void>;
}) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const confirm = () => {
    setBusy(true);
    onDelete().catch((e: Error) => {
      setError(e.message);
      setBusy(false);
    });
  };
  return (
    <Sheet
      title="Delete session?"
      onClose={onClose}
      footer={
        <div className="flex justify-end gap-2">
          <Button variant="ghost" onClick={onClose}>
            Cancel
          </Button>
          <Button variant="danger" onClick={confirm} disabled={busy} autoFocus>
            Delete
          </Button>
        </div>
      }
    >
      <p className="text-sm text-muted">
        <span className="font-medium text-fg">{title}</span> and its history will be permanently deleted. This cannot be undone.
      </p>
      {error && <p className="mt-2 text-sm text-danger">{error}</p>}
    </Sheet>
  );
}
