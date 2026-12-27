import { Search, Star, X } from 'lucide-react';
import type { KeyboardEvent, ReactNode, RefObject } from 'react';
import type { EngineConnectView } from '../../api/engines';
import type { ModelInfo } from '../../api/types';
import { cleanModelName } from '../../lib/models';
import { FAVORITES_PANEL, baseModelId, type ProviderEntry } from '../../lib/modelProviders';
import { isSameBaseModel } from '../../lib/modelTiers';
import type { PickerPane, PickerRow } from '../../lib/modelPickerNav';
import { ModelRow, OlderVersionsRow, ProviderChips, ProviderIcon, ProviderList, pressProps } from './ModelPickerPanels';
import { SignInPanel, type SignIn } from './SignInPanel';

export interface ModelPickerViewProps {
  listboxId: string;
  inputRef?: RefObject<HTMLInputElement | null>;
  listRef?: RefObject<HTMLDivElement | null>;
  query: string;
  onQueryChange: (query: string) => void;
  onInputKeyDown?: (event: KeyboardEvent<HTMLInputElement>) => void;
  onKeyDown?: (event: KeyboardEvent<HTMLDivElement>) => void;
  activeDescendant?: string;
  entries: ProviderEntry[];
  panel: string;
  pane: PickerPane;
  onSelectPanel: (key: string) => void;
  rows: PickerRow[];
  activeIndex: number;
  onHoverRow: (index: number) => void;
  value: string | null;
  /** Favorite base ids, or null when favorites are unavailable. */
  favoriteIds: ReadonlySet<string> | null;
  onToggleFavorite: (id: string) => void;
  hasReasoning: (model: ModelInfo) => boolean;
  onChoose: (id: string) => void;
  onToggleOlder: () => void;
  /** Set when the selected provider is signed out: shown instead of its models. */
  signIn?: SignIn | null;
  /** Resolves to true when that tool is still signed out. */
  onCheckSignIn?: () => Promise<boolean>;
  /** Starts one-click install + sign-in for the selected signed-out tool. */
  onConnectSignIn?: () => Promise<EngineConnectView>;
  /** Polls progress of a running one-click connect job. */
  onConnectSignInStatus?: () => Promise<EngineConnectView>;
  /** Sends a pasted sign-in code to that job. */
  onConnectSignInCode?: (code: string) => Promise<EngineConnectView>;
  /** Bottom bar (the selected model's effort slider). */
  footer?: ReactNode;
}

/** Two-panel picker body: search bar, provider list (chips on phones) and model list. */
export function ModelPickerView(props: ModelPickerViewProps) {
  const { listboxId, query, entries, panel, rows, value, favoriteIds } = props;
  const searching = query.trim().length > 0;
  const panelEntry = entries.find((entry) => entry.key === panel);
  const modelCount = rows.filter((row) => row.kind === 'model').length;
  const signIn = searching ? null : props.signIn;
  const olderSelected = rows.find((row) => row.kind === 'model' && row.nested && isSameBaseModel(value, row.model.id));

  return (
    <div className="flex h-[85dvh] min-h-0 shrink flex-col sm:h-[580px]" onKeyDown={props.onKeyDown}>
      <div className="relative shrink-0 p-2 sm:border-b sm:border-border/60">
        <Search className="pointer-events-none absolute left-5 top-1/2 h-4 w-4 -translate-y-1/2 text-faint" />
        <input
          ref={props.inputRef}
          autoFocus
          value={query}
          onChange={(e) => props.onQueryChange(e.target.value)}
          onKeyDown={props.onInputKeyDown}
          placeholder="Search all models"
          aria-label="Search models"
          role="combobox"
          aria-expanded
          aria-autocomplete="list"
          aria-controls={listboxId}
          aria-activedescendant={props.activeDescendant}
          className="min-h-[40px] w-full rounded-lg border border-border/60 bg-fg/[0.04] pl-9 pr-9 text-[16px] placeholder:text-faint focus:border-accent/60 focus:outline-none focus:ring-2 focus:ring-accent/25 sm:text-[13px]"
        />
        {searching && (
          <button
            type="button"
            aria-label="Clear search"
            {...pressProps(() => props.onQueryChange(''))}
            className="absolute right-4 top-1/2 flex h-6 w-6 -translate-y-1/2 items-center justify-center rounded-md text-faint hover:bg-fg/[0.07] hover:text-fg"
          >
            <X className="h-3.5 w-3.5" />
          </button>
        )}
      </div>
      <ProviderChips entries={entries} panel={panel} dimmed={searching} onSelect={props.onSelectPanel} />
      <div className="flex min-h-0 flex-1 border-t border-border/60 sm:border-t-0">
        <ProviderList
          entries={entries}
          panel={panel}
          focused={!searching && props.pane === 'providers'}
          dimmed={searching}
          idPrefix={`${listboxId}-prov-`}
          onSelect={props.onSelectPanel}
        />
        <div className="flex min-w-0 flex-1 flex-col">
          <div className="flex shrink-0 items-center gap-2 px-3.5 pb-1 pt-2.5">
            {!searching && panelEntry && <ProviderIcon provider={panelEntry.key} className="h-3.5 w-3.5" />}
            <span className="truncate text-[11px] font-semibold uppercase tracking-wide text-faint">
              {searching ? 'Results' : (panelEntry?.label ?? 'Models')}
            </span>
            <span className="ml-auto shrink-0 text-[11px] tabular-nums text-faint">
              {searching ? `${modelCount} ${modelCount === 1 ? 'match' : 'matches'}` : signIn ? null : (panelEntry?.count ?? modelCount)}
            </span>
          </div>
          {signIn && (
            <SignInPanel
              key={signIn.engine}
              {...signIn}
              onCheck={props.onCheckSignIn ?? (() => Promise.resolve(true))}
              onConnect={props.onConnectSignIn}
              onConnectStatus={props.onConnectSignInStatus}
              onConnectCode={props.onConnectSignInCode}
            />
          )}
          <div
            hidden={Boolean(signIn)}
            ref={props.listRef}
            id={listboxId}
            role="listbox"
            aria-label={searching ? 'Search results' : `${panelEntry?.label ?? 'Provider'} models`}
            className="scroll-thin min-h-0 flex-1 touch-pan-y overflow-y-auto overscroll-contain px-1.5 pb-1.5"
          >
            {rows.length === 0 && <EmptyState searching={searching} query={query} favorites={panel === FAVORITES_PANEL} />}
            {rows.map((row, idx) => {
              const domId = `${listboxId}-opt-${idx}`;
              const active = idx === props.activeIndex && (searching || props.pane === 'models');
              if (row.kind === 'older') {
                return (
                  <div key={`older-${row.group}`} className="pt-1">
                    <div className="mx-2.5 mb-1 h-px bg-border/60" aria-hidden />
                    <OlderVersionsRow
                      count={row.count}
                      expanded={row.expanded}
                      domId={domId}
                      active={active}
                      selectedLabel={olderSelected?.kind === 'model' ? cleanModelName(olderSelected.model.name) : null}
                      onToggle={props.onToggleOlder}
                      onHover={() => props.onHoverRow(idx)}
                    />
                  </div>
                );
              }
              const item = (
                <ModelRow
                  key={row.model.id}
                  model={row.model}
                  domId={domId}
                  active={active}
                  selected={isSameBaseModel(value, row.model.id)}
                  favorite={favoriteIds ? favoriteIds.has(baseModelId(row.model.id)) : null}
                  reasoning={props.hasReasoning(row.model)}
                  showProvider={searching || panel === FAVORITES_PANEL}
                  nested={row.nested}
                  onChoose={props.onChoose}
                  onToggleFavorite={props.onToggleFavorite}
                  onHover={() => props.onHoverRow(idx)}
                />
              );
              if (!row.header) return item;
              return (
                <div key={`group-${row.group}`} role="presentation">
                  <div className="px-2.5 pb-1 pt-3 text-[11px] font-semibold uppercase tracking-wide text-faint first:pt-1" aria-hidden>
                    {row.header}
                  </div>
                  {item}
                </div>
              );
            })}
          </div>
          <KeyHints searching={searching} />
        </div>
      </div>
      {props.footer}
    </div>
  );
}

function EmptyState({ searching, query, favorites }: { searching: boolean; query: string; favorites: boolean }) {
  if (searching) return <p className="px-3 py-10 text-center text-sm text-muted">No models match “{query.trim()}”</p>;
  if (favorites) {
    return (
      <div className="flex flex-col items-center gap-2 px-6 py-12 text-center">
        <Star className="h-6 w-6 text-faint" aria-hidden />
        <p className="text-sm text-muted">Star models to pin them here</p>
      </div>
    );
  }
  return <p className="px-3 py-10 text-center text-sm text-muted">No models</p>;
}

function KeyHints({ searching }: { searching: boolean }) {
  const hint = (keys: string, label: string) => (
    <span className="flex items-center gap-1">
      <kbd className="rounded border border-border/60 px-1 font-sans text-[10px] leading-4 text-muted">{keys}</kbd>
      {label}
    </span>
  );
  return (
    <div className="hidden shrink-0 items-center gap-3 border-t border-border/60 px-3.5 py-1.5 text-[11px] text-faint sm:flex">
      {hint('↑↓', 'navigate')}
      {!searching && hint('←→', 'providers')}
      {hint('↵', 'select')}
      {hint('esc', searching ? 'clear' : 'close')}
    </div>
  );
}
