import { clsx } from 'clsx';
import { Check, ChevronRight } from 'lucide-react';
import { useRef, type ReactNode } from 'react';
import { createPortal } from 'react-dom';
import type { ModelInfo } from '../../api/types';
import { formatTokens } from '../../lib/format';
import { EngineIcon, externalEngine } from '../ui/EngineIcon';

/** One selectable model row (shared by the main list, inline accordion and flyout). */
export function ModelOptionRow({
  model,
  domId,
  active,
  selected,
  nested = false,
  onChoose,
  onHover,
}: {
  model: ModelInfo;
  domId?: string;
  active: boolean;
  selected: boolean;
  nested?: boolean;
  onChoose: (id: string) => void;
  onHover?: () => void;
}) {
  const choseRef = useRef(false);
  return (
    <button
      id={domId}
      type="button"
      role="option"
      aria-selected={selected}
      data-active={active ? 'true' : undefined}
      onPointerDown={(e) => {
        // WKWebView can drop click on first click when input has focus; select immediately for primary mouse button only.
        if (e.pointerType === 'mouse' && e.button === 0) {
          e.preventDefault();
          choseRef.current = true;
          onChoose(model.id);
        }
      }}
      onMouseDown={(e) => e.preventDefault()}
      onPointerMove={(e) => {
        if (e.pointerType === 'mouse' && !active) onHover?.();
      }}
      onClick={() => {
        if (choseRef.current) {
          choseRef.current = false;
          return;
        }
        onChoose(model.id);
      }}
      className={clsx(
        'flex min-h-[44px] w-full items-center gap-2 rounded-lg py-1.5 pr-3 text-left focus:outline-none',
        nested ? 'pl-7' : 'pl-3',
        active ? 'bg-accent/10' : 'hover:bg-raised focus:bg-raised',
      )}
    >
      <EngineIcon engine={externalEngine(model.provider, model.id)} className="h-4 w-4 shrink-0" />
      <span className="min-w-0 flex-1">
        <span className="block truncate text-sm">{model.name}</span>
        <span className="block truncate font-mono text-[11px] text-faint">
          {model.id}
          {model.contextWindowTokens ? ` · ${formatTokens(model.contextWindowTokens)} ctx` : ''}
          {model.isActive ? ' · default' : ''}
        </span>
      </span>
      {selected && <Check className="h-4 w-4 shrink-0 text-accent" />}
    </button>
  );
}

/** Trailing "More models ›" row of a provider group. */
export function MoreModelsRow({
  provider,
  count,
  domId,
  active,
  expanded,
  inline,
  selectedLabel,
  rowRef,
  onToggle,
  onHoverOpen,
  onHoverCancel,
}: {
  provider: string;
  count: number;
  domId?: string;
  active: boolean;
  expanded: boolean;
  inline: boolean;
  /** Short name of the selected model when it lives in this group's secondary list. */
  selectedLabel?: string | null;
  rowRef?: (el: HTMLButtonElement | null) => void;
  onToggle: () => void;
  onHoverOpen?: () => void;
  onHoverCancel?: () => void;
}) {
  const openedRef = useRef(false);
  return (
    <button
      ref={rowRef}
      id={domId}
      type="button"
      role="option"
      aria-selected={false}
      aria-haspopup={inline ? undefined : 'listbox'}
      aria-expanded={expanded}
      aria-label={`More ${provider} models (${count})`}
      data-active={active ? 'true' : undefined}
      data-more-row={provider}
      onPointerDown={(e) => {
        if (e.pointerType === 'mouse' && e.button === 0) {
          e.preventDefault();
          openedRef.current = true;
          onToggle();
        }
      }}
      onMouseDown={(e) => e.preventDefault()}
      onPointerEnter={(e) => e.pointerType === 'mouse' && onHoverOpen?.()}
      onPointerLeave={(e) => e.pointerType === 'mouse' && onHoverCancel?.()}
      onClick={() => {
        if (openedRef.current) {
          openedRef.current = false;
          return;
        }
        onToggle();
      }}
      className={clsx(
        'flex min-h-[44px] w-full items-center gap-2 rounded-lg px-3 py-1.5 text-left text-sm focus:outline-none',
        active || (expanded && !inline) ? 'bg-accent/10' : 'hover:bg-raised focus:bg-raised',
      )}
    >
      <span className="flex h-4 w-4 shrink-0 items-center justify-center">
        {selectedLabel ? <Check className="h-4 w-4 text-accent" /> : null}
      </span>
      <span className="min-w-0 flex-1 truncate">
        More models
        {selectedLabel ? <span className="text-muted"> · {selectedLabel}</span> : null}
      </span>
      <span className="shrink-0 text-[11px] text-faint">{count}</span>
      <ChevronRight className={clsx('h-4 w-4 shrink-0 text-faint transition-transform', inline && expanded && 'rotate-90')} />
    </button>
  );
}

/** Flyout list body (no portal), rendered beside the picker. */
export function MoreModelsList({
  provider,
  models,
  activeIndex,
  idPrefix,
  isSelected,
  onChoose,
  onHover,
}: {
  provider: string;
  models: ModelInfo[];
  activeIndex: number;
  idPrefix: string;
  isSelected: (id: string) => boolean;
  onChoose: (id: string) => void;
  onHover: (index: number) => void;
}) {
  return (
    <div className="scroll-thin min-h-0 flex-1 overflow-y-auto p-1 overscroll-contain" role="listbox" aria-label={`More ${provider} models`}>
      <div className="px-3 py-1 text-[11px] font-semibold uppercase tracking-wide text-faint">{provider}</div>
      {models.map((model, idx) => (
        <ModelOptionRow
          key={model.id}
          model={model}
          domId={`${idPrefix}-${idx}`}
          active={idx === activeIndex}
          selected={isSelected(model.id)}
          onChoose={onChoose}
          onHover={() => onHover(idx)}
        />
      ))}
    </div>
  );
}

/** Portalled, fixed-position surface matching the Popover panel; counts as "inside" the popover. */
export function FlyoutSurface({
  left,
  top,
  width,
  maxHeight,
  children,
}: {
  left: number;
  top: number;
  width: number;
  maxHeight: number;
  children: ReactNode;
}) {
  return createPortal(
    <div
      data-popover-inside=""
      className="fixed z-popover flex flex-col rounded-xl border border-border bg-surface text-fg shadow-2xl shadow-black/40"
      style={{ left, top, width, maxHeight }}
    >
      {children}
    </div>,
    document.body,
  );
}
