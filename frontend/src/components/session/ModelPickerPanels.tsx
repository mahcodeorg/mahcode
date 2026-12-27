import { clsx } from 'clsx';
import { Brain, Check, ChevronRight, Star } from 'lucide-react';
import type { ModelInfo } from '../../api/types';
import { FAVORITES_PANEL, formatContextWindow, providerKey, providerLabel, type ProviderEntry } from '../../lib/modelProviders';
import { EngineIcon, externalEngine } from '../ui/EngineIcon';

/** Provider mark: star for Favorites, brand icon for external engines, else a monogram. */
export function ProviderIcon({ provider, className = 'h-4 w-4' }: { provider: string; className?: string }) {
  if (provider === FAVORITES_PANEL) return <Star className={clsx(className, 'shrink-0 text-warn')} aria-hidden />;
  const engine = externalEngine(provider);
  if (engine) return <EngineIcon engine={engine} className={clsx(className, 'shrink-0')} />;
  return (
    <span
      aria-hidden
      className={clsx(className, 'flex shrink-0 items-center justify-center rounded-[5px] border border-border/60 bg-fg/[0.04] text-[9px] font-semibold uppercase leading-none text-muted')}
    >
      {providerLabel(provider).charAt(0)}
    </span>
  );
}

/** Keeps the search field focused when a mouse presses a control inside the picker. */
const keepFocus = (event: { preventDefault: () => void }) => event.preventDefault();

let lastMousePress = 0;
const CLICK_AFTER_PRESS_MS = 700;

type PressEvent = { pointerType?: string; button?: number; preventDefault: () => void; stopPropagation: () => void };

/**
 * Runs `action` on the primary mouse press instead of on click: WKWebView (the
 * Mac app) drops the first click while the search field has focus. The click
 * that a normal browser still fires afterwards is ignored so toggles do not
 * run twice; touch and keyboard activation keep using click.
 */
export function pressProps(action: () => void) {
  return {
    onPointerDown: (e: PressEvent) => {
      if (e.pointerType !== 'mouse' || e.button !== 0) return;
      e.preventDefault();
      e.stopPropagation();
      lastMousePress = Date.now();
      action();
    },
    onMouseDown: keepFocus,
    onClick: (e: PressEvent) => {
      e.stopPropagation();
      if (Date.now() - lastMousePress < CLICK_AFTER_PRESS_MS) return;
      action();
    },
  };
}

/** Desktop left panel: Favorites + one entry per provider. */
export function ProviderList({
  entries,
  panel,
  focused,
  dimmed,
  idPrefix,
  onSelect,
}: {
  entries: ProviderEntry[];
  panel: string;
  /** Arrow keys currently drive this list. */
  focused: boolean;
  /** A search query is active: selection is ignored. */
  dimmed: boolean;
  idPrefix: string;
  onSelect: (key: string) => void;
}) {
  return (
    <div
      role="listbox"
      aria-label="Providers"
      className={clsx(
        'scroll-thin hidden w-48 shrink-0 flex-col gap-0.5 overflow-y-auto overscroll-contain border-r border-border/60 bg-shell p-1.5 transition-opacity sm:flex md:w-52',
        dimmed && 'opacity-50',
      )}
    >
      {entries.map((entry) => {
        const selected = entry.key === panel && !dimmed;
        return (
          <button
            key={entry.key}
            id={`${idPrefix}${entry.key}`}
            type="button"
            role="option"
            aria-selected={selected}
            {...pressProps(() => onSelect(entry.key))}
            className={clsx(
              'relative flex min-h-[34px] w-full shrink-0 items-center gap-2.5 rounded-lg px-2.5 text-left text-[13px] focus:outline-none',
              selected ? 'selected-bar bg-accent/[0.12] font-medium text-fg' : 'text-muted hover:bg-fg/[0.05] hover:text-fg',
              selected && focused && 'ring-1 ring-inset ring-accent/50',
              entry.key === FAVORITES_PANEL && 'mb-1',
            )}
          >
            <ProviderIcon provider={entry.key} className="h-4 w-4" />
            {entry.signedOut ? (
              <span className="min-w-0 flex-1 py-1">
                <span className="block truncate">{entry.label}</span>
                <span className="block truncate text-[11px] font-normal text-faint">Not signed in</span>
              </span>
            ) : (
              <>
                <span className="min-w-0 flex-1 truncate">{entry.label}</span>
                <span className="shrink-0 text-[11px] tabular-nums text-faint">{entry.count}</span>
              </>
            )}
          </button>
        );
      })}
    </div>
  );
}

/** Phone variant of the provider list: a horizontal chip row under the search bar. */
export function ProviderChips({
  entries,
  panel,
  dimmed,
  onSelect,
}: {
  entries: ProviderEntry[];
  panel: string;
  dimmed: boolean;
  onSelect: (key: string) => void;
}) {
  // With a signed-out tool the chips are a full touch target, to reach its sign-in help.
  const tall = entries.some((entry) => entry.signedOut);
  return (
    <div
      role="tablist"
      aria-label="Providers"
      className={clsx('no-scrollbar flex shrink-0 gap-1.5 overflow-x-auto px-3 pb-2 transition-opacity sm:hidden', dimmed && 'opacity-50')}
    >
      {entries.map((entry) => {
        const selected = entry.key === panel && !dimmed;
        return (
          <button
            key={entry.key}
            type="button"
            role="tab"
            aria-selected={selected}
            {...pressProps(() => onSelect(entry.key))}
            className={clsx(
              'flex shrink-0 items-center gap-1.5 rounded-full border px-3 text-xs',
              tall ? 'h-11' : 'h-8',
              selected ? 'border-accent/50 bg-accent/10 text-fg' : 'border-border text-muted',
            )}
          >
            <ProviderIcon provider={entry.key} className="h-3.5 w-3.5" />
            <span className="whitespace-nowrap">{entry.label}</span>
            <span className="whitespace-nowrap tabular-nums text-faint">{entry.signedOut ? 'Not signed in' : entry.count}</span>
          </button>
        );
      })}
    </div>
  );
}

/** One selectable model row with an optional favorite star. */
export function ModelRow({
  model,
  domId,
  active,
  selected,
  favorite,
  reasoning,
  showProvider = false,
  nested = false,
  onChoose,
  onToggleFavorite,
  onHover,
}: {
  model: ModelInfo;
  domId?: string;
  active: boolean;
  selected: boolean;
  /** Favorite state, or null when favorites are unavailable (star hidden). */
  favorite: boolean | null;
  reasoning: boolean;
  /** Name the provider in the meta line (Favorites / search results). */
  showProvider?: boolean;
  nested?: boolean;
  onChoose: (id: string) => void;
  onToggleFavorite?: (id: string) => void;
  onHover?: () => void;
}) {
  const slash = model.id.indexOf('/');
  const shortId = slash > 0 ? model.id.slice(slash + 1) : model.id;
  const provider = providerKey(model);
  return (
    <div
      id={domId}
      role="option"
      aria-selected={selected}
      data-active={active ? 'true' : undefined}
      title={model.id}
      onPointerDown={(e) => {
        // WKWebView can drop the first click while the search field has focus; select on mouse press.
        if (e.pointerType === 'mouse' && e.button === 0) {
          e.preventDefault();
          onChoose(model.id);
        }
      }}
      onMouseDown={keepFocus}
      onPointerMove={(e) => {
        if (e.pointerType === 'mouse' && !active) onHover?.();
      }}
      onClick={() => onChoose(model.id)}
      className={clsx(
        'group relative flex min-h-[46px] w-full cursor-pointer select-none items-center gap-2.5 rounded-lg py-1.5 pr-1.5',
        nested ? 'pl-8' : 'pl-2.5',
        selected && 'selected-bar bg-accent/[0.12]',
        active && !selected && 'bg-fg/[0.07]',
        active && selected && 'bg-accent/[0.18]',
        !active && !selected && 'hover:bg-fg/[0.05]',
      )}
    >
      {(showProvider || externalEngine(model.provider, model.id)) && <ProviderIcon provider={provider} className="h-4 w-4" />}
      <span className="min-w-0 flex-1">
        <span className={clsx('block truncate text-[13px]', selected ? 'font-medium text-fg' : 'text-fg')}>{model.name}</span>
        <span className="flex min-w-0 items-center gap-1.5 text-[11px] text-faint">
          {showProvider && <span className="shrink-0 text-muted">{providerLabel(provider)}</span>}
          <span className="truncate font-mono">{shortId}</span>
          {model.contextWindowTokens ? <span className="shrink-0 tabular-nums">· {formatContextWindow(model.contextWindowTokens)}</span> : null}
          {model.isActive && <span className="shrink-0">· default</span>}
          {reasoning && (
            <span className="ml-0.5 inline-flex shrink-0 items-center gap-0.5 rounded bg-accent/[0.14] px-1 py-px text-[10px] font-medium text-accent">
              <Brain className="h-2.5 w-2.5" aria-hidden />
              Reasoning
            </span>
          )}
        </span>
      </span>
      {favorite !== null && (
        <button
          type="button"
          aria-label={favorite ? `Unpin ${model.name} from favorites` : `Pin ${model.name} to favorites`}
          aria-pressed={favorite}
          tabIndex={-1}
          {...pressProps(() => onToggleFavorite?.(model.id))}
          className={clsx(
            'flex h-8 w-8 shrink-0 items-center justify-center rounded-md hover:bg-fg/[0.07] focus:outline-none',
            favorite ? 'text-warn' : 'text-faint hover:text-muted',
            !favorite && !active && 'can-hover:opacity-0 can-hover:group-hover:opacity-100',
          )}
        >
          <Star className={clsx('h-4 w-4', favorite && 'fill-current')} />
        </button>
      )}
      <span className="flex h-4 w-4 shrink-0 items-center justify-center">{selected && <Check className="h-4 w-4 text-accent" />}</span>
    </div>
  );
}

/** Collapsible "Older versions" toggle at the bottom of a provider's list. */
export function OlderVersionsRow({
  count,
  expanded,
  domId,
  active,
  selectedLabel,
  onToggle,
  onHover,
}: {
  count: number;
  expanded: boolean;
  domId?: string;
  active: boolean;
  /** Name of the current model when it is one of the older versions. */
  selectedLabel?: string | null;
  onToggle: () => void;
  onHover?: () => void;
}) {
  return (
    <div
      id={domId}
      role="option"
      aria-selected={false}
      aria-expanded={expanded}
      aria-label={`Older versions (${count})`}
      data-active={active ? 'true' : undefined}
      {...pressProps(onToggle)}
      onPointerMove={(e) => {
        if (e.pointerType === 'mouse' && !active) onHover?.();
      }}
      className={clsx(
        'flex min-h-[38px] w-full cursor-pointer select-none items-center gap-2 rounded-lg px-2.5 text-xs text-muted',
        active ? 'bg-accent/10 text-fg' : 'hover:bg-raised hover:text-fg',
      )}
    >
      <ChevronRight className={clsx('h-3.5 w-3.5 shrink-0 text-faint transition-transform', expanded && 'rotate-90')} />
      <span className="min-w-0 flex-1 truncate">
        Older versions
        {!expanded && selectedLabel ? <span className="text-faint"> · {selectedLabel}</span> : null}
      </span>
      <span className="shrink-0 tabular-nums text-faint">{count}</span>
    </div>
  );
}
