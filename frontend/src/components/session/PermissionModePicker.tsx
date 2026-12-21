import { clsx } from 'clsx';
import { Check, ChevronDown, FilePenLine, Hand, ShieldAlert } from 'lucide-react';
import { useCallback, useEffect, useRef, useState, type KeyboardEvent, type ReactNode } from 'react';
import {
  DEFAULT_PERMISSION_MODE,
  PERMISSION_MODE_LABELS,
  type PermissionMode,
} from '../../api/permissions';
import { Popover } from '../ui/Popover';

const MODE_DESCRIPTIONS: Record<PermissionMode, string> = {
  'full-access': 'Run tools and commands without asking',
  'accept-edits': 'Auto-approve file edits; ask before running commands',
  ask: 'Ask before editing files or running commands',
};

function modeIcon(mode: PermissionMode, className = 'h-3.5 w-3.5 shrink-0'): ReactNode {
  switch (mode) {
    case 'full-access':
      return <ShieldAlert className={clsx(className, 'text-warn')} aria-hidden />;
    case 'accept-edits':
      return <FilePenLine className={clsx(className, 'text-muted')} aria-hidden />;
    case 'ask':
      return <Hand className={clsx(className, 'text-muted')} aria-hidden />;
  }
}

export interface PermissionModePickerProps {
  /** Stored session override (`null` = inherit default). */
  value: PermissionMode | null | undefined;
  /** Resolved effective mode (used for the `"Default (<mode>)"` label). */
  effectiveMode?: PermissionMode;
  /** Modes supported by this session's engine; picker hides when absent or empty. */
  permissionModes?: PermissionMode[] | null;
  onChange: (mode: PermissionMode | null) => void;
  disabled?: boolean;
  placement?: 'up' | 'down';
  className?: string;
}

export function PermissionModePicker({
  value,
  effectiveMode = DEFAULT_PERMISSION_MODE,
  permissionModes,
  onChange,
  disabled = false,
  placement = 'up',
  className,
}: PermissionModePickerProps) {
  const [open, setOpen] = useState(false);
  const triggerRef = useRef<HTMLButtonElement>(null);
  const listRef = useRef<HTMLDivElement>(null);

  const close = useCallback(() => setOpen(false), []);

  useEffect(() => {
    if (!open) return;
    requestAnimationFrame(() => {
      const selected = listRef.current?.querySelector<HTMLButtonElement>('[role="option"][aria-selected="true"]');
      const first = listRef.current?.querySelector<HTMLButtonElement>('[role="option"]');
      (selected ?? first)?.focus();
    });
  }, [open]);

  // Older daemons (pre-P5-U2) do not send `permission_modes`: hide cleanly.
  if (!permissionModes || permissionModes.length === 0) {
    return null;
  }

  const currentMode: PermissionMode = value ?? effectiveMode;
  const triggerLabel =
    value === null || value === undefined
      ? `Default (${PERMISSION_MODE_LABELS[effectiveMode]})`
      : PERMISSION_MODE_LABELS[value];

  const choose = (next: PermissionMode | null) => {
    if (next !== (value ?? null)) {
      onChange(next);
    }
    close();
    triggerRef.current?.focus();
  };

  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.key !== 'ArrowDown' && event.key !== 'ArrowUp') return;
    const options = [...(listRef.current?.querySelectorAll<HTMLButtonElement>('[role="option"]') ?? [])];
    if (options.length === 0) return;
    event.preventDefault();
    const index = options.indexOf(document.activeElement as HTMLButtonElement);
    const next =
      event.key === 'ArrowDown'
        ? (index + 1) % options.length
        : index <= 0
          ? options.length - 1
          : index - 1;
    options[next]?.focus();
  };

  return (
    <>
      <button
        ref={triggerRef}
        type="button"
        disabled={disabled}
        onClick={() => setOpen((v) => !v)}
        aria-haspopup="listbox"
        aria-expanded={open}
        aria-label={`Permission mode: ${triggerLabel}`}
        title={triggerLabel}
        className={clsx(
          'flex h-8 min-w-0 items-center gap-1.5 rounded-lg px-2 text-xs transition-colors hover:bg-fg/[0.07] disabled:cursor-not-allowed disabled:opacity-40',
          currentMode === 'full-access' ? 'text-warn' : 'text-muted hover:text-fg',
          className,
        )}
      >
        {modeIcon(currentMode)}
        <span className="truncate">{triggerLabel}</span>
        <ChevronDown className="h-3 w-3 shrink-0 opacity-70" aria-hidden />
      </button>

      {open && (
        <Popover
          anchorRef={triggerRef}
          onClose={close}
          side={placement}
          align="start"
          width={300}
          maxHeight={320}
          label="Permission mode"
        >
          <div ref={listRef} role="listbox" aria-label="Permission mode" onKeyDown={onKeyDown} className="p-1.5">
            <button
              type="button"
              role="option"
              aria-selected={value === null || value === undefined}
              onClick={() => choose(null)}
              className={clsx(
                'flex w-full items-start gap-2.5 rounded-lg px-2.5 py-2 text-left transition-colors hover:bg-raised',
                (value === null || value === undefined) && 'bg-raised/70',
              )}
            >
              <span className="mt-0.5 shrink-0">{modeIcon(effectiveMode)}</span>
              <span className="min-w-0 flex-1">
                <span className="block text-xs font-medium text-fg">
                  Default ({PERMISSION_MODE_LABELS[effectiveMode]})
                </span>
                <span className="block text-[11px] text-muted">Inherit workspace/app default</span>
              </span>
              {(value === null || value === undefined) && (
                <Check className="mt-0.5 h-3.5 w-3.5 shrink-0 text-accent" aria-hidden />
              )}
            </button>

            <div className="my-1 h-px bg-border" />

            {permissionModes.map((mode) => {
              const selected = value === mode;
              return (
                <button
                  key={mode}
                  type="button"
                  role="option"
                  aria-selected={selected}
                  onClick={() => choose(mode)}
                  className={clsx(
                    'flex w-full items-start gap-2.5 rounded-lg px-2.5 py-2 text-left transition-colors hover:bg-raised',
                    selected && 'bg-raised/70',
                  )}
                >
                  <span className="mt-0.5 shrink-0">{modeIcon(mode)}</span>
                  <span className="min-w-0 flex-1">
                    <span
                      className={clsx(
                        'block text-xs font-medium',
                        mode === 'full-access' ? 'text-warn' : 'text-fg',
                      )}
                    >
                      {PERMISSION_MODE_LABELS[mode]}
                    </span>
                    <span className="block text-[11px] text-muted">{MODE_DESCRIPTIONS[mode]}</span>
                  </span>
                  {selected && <Check className="mt-0.5 h-3.5 w-3.5 shrink-0 text-accent" aria-hidden />}
                </button>
              );
            })}
          </div>
        </Popover>
      )}
    </>
  );
}
