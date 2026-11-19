import { Loader2 } from 'lucide-react';
import { useEffect, useMemo, useRef, useState } from 'react';
import type { HandoffStreamEvent, ModelInfo } from '../../api/types';
import { COMMAND_CATALOG } from '../../lib/commands';
import { Sheet } from '../ui/Sheet';
import { Button, inputClass } from '../ui/primitives';
import { ModelPicker } from './ModelPicker';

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
  loadCachedModel: () => Promise<string | null>;
  onClose: () => void;
  onConfirm: (
    model: string,
    overrideCurrent: boolean,
    onEvent: (event: HandoffStreamEvent) => void,
  ) => Promise<void>;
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
  const [busy, setBusy] = useState(false);
  const [overrideCurrent, setOverrideCurrent] = useState(false);
  const [stage, setStage] = useState<string>('Preparing handoff…');
  const [streamedText, setStreamedText] = useState('');
  const [thinkingText, setThinkingText] = useState('');
  const [error, setError] = useState<string | null>(null);
  const previewRef = useRef<HTMLPreElement>(null);

  useEffect(() => {
    if (previewRef.current) {
      previewRef.current.scrollTop = previewRef.current.scrollHeight;
    }
  }, [streamedText, thinkingText]);

  useEffect(() => {
    if (readCachedHandoffModel()) return;
    let active = true;
    void loadCachedModel()
      .then((serverModel) => {
        if (!active || !serverModel || isExternalCliModelId(serverModel)) return;
        if (nativeModels.some((m) => m.id === serverModel)) {
          writeCachedHandoffModel(serverModel);
          setSelectedModel(serverModel);
        }
      })
      .catch(() => undefined);
    return () => {
      active = false;
    };
  }, [loadCachedModel, nativeModels]);

  const confirm = () => {
    if (!selectedModel || busy) return;
    setBusy(true);
    setError(null);
    setStreamedText('');
    setThinkingText('');
    setStage(`Summarizing with ${selectedModel}…`);
    writeCachedHandoffModel(selectedModel);
    onConfirm(selectedModel, overrideCurrent, (event) => {
      if (event.type === 'status') {
        if (event.stage === 'replacing_session') setStage('Replacing current session…');
        else if (event.stage === 'creating_session') setStage('Creating new session…');
        else if (event.stage === 'streaming') setStage(`Summarizing with ${event.model ?? selectedModel}…`);
      } else if (event.type === 'thinking') {
        setThinkingText((prev) => prev + event.delta);
      } else if (event.type === 'delta') {
        setStreamedText((prev) => prev + event.delta);
      }
    })
      .then(onClose)
      .catch((e: Error) => {
        setError(e.message);
        setBusy(false);
      });
  };

  return (
    <Sheet
      title="Handoff session"
      size={busy ? 'lg' : 'md'}
      animatedBorder={busy}
      onClose={busy ? () => undefined : onClose}
      footer={
        busy ? (
          <div className="flex items-center justify-between gap-3 text-xs text-muted">
            <span className="flex items-center gap-2">
              <Loader2 className="h-3.5 w-3.5 shrink-0 animate-spin text-accent" />
              <span>{stage}</span>
            </span>
            <span>
              {streamedText
                ? `${streamedText.length.toLocaleString()} chars`
                : thinkingText
                  ? 'Reasoning…'
                  : 'Waiting…'}
            </span>
          </div>
        ) : (
          <div className="flex justify-end gap-2">
            <Button variant="ghost" onClick={onClose}>
              Cancel
            </Button>
            <Button variant="primary" onClick={confirm} disabled={!selectedModel} autoFocus>
              Confirm
            </Button>
          </div>
        )
      }
    >
      {busy ? (
        <pre
          ref={previewRef}
          className="scroll-thin max-h-[55dvh] min-h-[16rem] overflow-y-auto whitespace-pre-wrap rounded-lg border border-border bg-bg/60 p-4 font-mono text-xs leading-relaxed text-fg"
        >
          {streamedText ? (
            streamedText
          ) : thinkingText ? (
            <span className="italic text-muted">{thinkingText}</span>
          ) : (
            <span className="text-muted">Waiting for model response…</span>
          )}
        </pre>
      ) : (
        <>
          <p className="mb-3 text-sm text-muted">
            Choose a model to summarize this session and create a new session in the same project. External CLIs (Claude Code / Antigravity / Codex) will not be triggered.
          </p>
          <div className="flex flex-col gap-1.5">
            <label className="text-xs font-medium text-muted">Handoff model</label>
            <ModelPicker models={nativeModels} value={selectedModel} onChange={setSelectedModel} placement="down" />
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
          {error && <p className="mt-2 text-sm text-danger">{error}</p>}
        </>
      )}
    </Sheet>
  );
}
