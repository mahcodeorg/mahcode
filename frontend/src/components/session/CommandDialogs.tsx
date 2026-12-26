import { useEffect, useMemo, useRef, useState } from 'react';
import type { HandoffModelPreference, ModelInfo } from '../../api/types';
import { COMMAND_CATALOG } from '../../lib/commands';
import { Sheet } from '../ui/Sheet';
import { Button, inputClass } from '../ui/primitives';
import { handoffPreset } from './handoffPreset';
import { ModelPicker } from './ModelPicker';
import { UtilitySettingsLink } from '../ui/ErrorText';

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

const HANDOFF_MODEL_STORAGE_KEY = 'mahcode.handoffModel';

function isExternalCliModelId(id: string): boolean {
  const lower = id.toLowerCase();
  return (
    lower.startsWith('claude-code/') ||
    lower.startsWith('claude-cli/') ||
    lower.startsWith('antigravity/') ||
    lower.startsWith('agy/') ||
    lower.startsWith('codex/') ||
    lower.startsWith('codex-cli/')
  );
}

function readCachedHandoffModel(): string | null {
  try {
    return typeof localStorage === 'undefined' ? null : localStorage.getItem(HANDOFF_MODEL_STORAGE_KEY);
  } catch {
    return null;
  }
}

function writeCachedHandoffModel(model: string): void {
  try {
    if (typeof localStorage !== 'undefined') localStorage.setItem(HANDOFF_MODEL_STORAGE_KEY, model);
  } catch {
    // Ignore storage quota / private mode errors.
  }
}

export function HandoffSheet({
  models,
  currentModel,
  loadCachedModel,
  onClose,
  onConfirm,
}: {
  models: ModelInfo[];
  currentModel: string | null;
  /** The saved utility model for this chat, and whether it is a Private one. */
  loadCachedModel: () => Promise<HandoffModelPreference | null>;
  onClose: () => void;
  onConfirm: (model: string, overrideCurrent: boolean) => void;
}) {
  const nativeModels = useMemo(() => models.filter((m) => !isExternalCliModelId(m.id)), [models]);
  const [selectedModel, setSelectedModel] = useState<string | null>(() => {
    const cached = readCachedHandoffModel();
    if (cached && !isExternalCliModelId(cached) && nativeModels.some((m) => m.id === cached)) return cached;
    if (currentModel && !isExternalCliModelId(currentModel) && nativeModels.some((m) => m.id === currentModel)) {
      return currentModel;
    }
    return nativeModels[0]?.id ?? null;
  });
  const [overrideCurrent, setOverrideCurrent] = useState(false);

  /** Undefined until the daemon has said which utility model this chat uses. */
  const [privateWork, setPrivateWork] = useState<boolean>();
  const [privateModel, setPrivateModel] = useState<string | null>(null);
  const [unknown, setUnknown] = useState(false);
  // A model picked by hand is never replaced by a late answer.
  const picked = useRef(false);
  const pick = (model: string) => {
    picked.current = true;
    setSelectedModel(model);
  };
  // Asked once per opening: a new callback on every render must not undo a pick.
  const load = useRef(loadCachedModel);
  useEffect(() => {
    let active = true;
    void load
      .current()
      .catch(() => 'failed' as const)
      .then((saved) => {
        if (!active) return;
        const preset = handoffPreset(saved, {
          usable: (model) => !isExternalCliModelId(model) && nativeModels.some((m) => m.id === model),
          picked: picked.current,
          remembered: !!readCachedHandoffModel(),
        });
        setPrivateWork(preset.section === 'private');
        setPrivateModel(preset.privateModel);
        setUnknown(preset.section === 'unknown');
        if (preset.select !== undefined) setSelectedModel(preset.select);
        if (preset.section === 'general' && preset.select) writeCachedHandoffModel(preset.select);
      });
    return () => {
      active = false;
    };
  }, [nativeModels]);

  // The run itself is shown in the session's progress card, so the dialog only
  // picks the model and closes.
  const confirm = () => {
    if (!selectedModel || privateWork === undefined) return;
    if (!privateWork && !unknown) writeCachedHandoffModel(selectedModel);
    onConfirm(selectedModel, overrideCurrent);
  };

  return (
    <Sheet
      title="Handoff session"
      onClose={onClose}
      footer={
        <div className="flex justify-end gap-2">
          <Button variant="ghost" onClick={onClose}>
            Cancel
          </Button>
          <Button variant="primary" onClick={confirm} disabled={!selectedModel || privateWork === undefined} autoFocus>
            Confirm
          </Button>
        </div>
      }
    >
      <p className="mb-3 text-sm text-muted">
        Choose a model to summarize this session and create a new session in the same project. External CLIs (Claude Code / Antigravity / Codex) will not be triggered.
      </p>
      <div className="flex flex-col gap-1.5">
        <label className="text-xs font-medium text-muted">Handoff model</label>
        <ModelPicker models={nativeModels} value={selectedModel} onChange={pick} placement="down" />
        {unknown && (
          <p className="text-xs text-warn">
            Could not check which utility model this chat uses. Pick the model for this handoff.
          </p>
        )}
        {privateWork && (
          <p className="text-xs text-muted">
            This chat’s background work uses the Private utility model.
            {selectedModel && selectedModel !== privateModel && ' This handoff will use the model you picked instead.'}
            {!selectedModel && (
              <>
                {' '}
                None is chosen. <UtilitySettingsLink onOpen={onClose} />
              </>
            )}
          </p>
        )}
      </div>
      <label className="mt-3 flex cursor-pointer select-none items-center gap-2 text-sm text-fg">
        <input
          type="checkbox"
          checked={overrideCurrent}
          onChange={(e) => setOverrideCurrent(e.target.checked)}
          className="h-4 w-4 rounded border-border accent-accent"
        />
        <span>Override current session instead of creating a new one</span>
      </label>
      {nativeModels.length === 0 && (
        <p className="mt-2 text-sm text-danger">No native LLM models available for handoff summarization.</p>
      )}
    </Sheet>
  );
}
