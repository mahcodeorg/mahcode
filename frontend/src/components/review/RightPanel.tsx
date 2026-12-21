import { clsx } from 'clsx';
import { X } from 'lucide-react';
import { useId, useRef, useState, type KeyboardEvent } from 'react';
import type { WorkspaceHttpClient } from '../../api/workspacesHttp';
import { ChangesTab, type ChangesTabSnapshot } from './ChangesTab';
import { ChecksTab, type ChecksTabSnapshot } from './ChecksTab';
import { NotesTab, type NotesTabSnapshot } from './NotesTab';

export type ReviewTabId = 'changes' | 'checks' | 'notes';

export interface RightPanelProps {
  workspaceId: string;
  onClose?: () => void;
  /** @deprecated Legacy callback kept for layout compatibility; ChecksTab/NotesTab now call server routes directly. */
  onSendToAgent?: (text: string) => void;
  focusedSessionId?: string | null;
  onOpenSession?: (sessionId: string) => void;
  client?: WorkspaceHttpClient;
  baseBranch?: string;
  initialTab?: ReviewTabId;
  initialChangesSnapshot?: ChangesTabSnapshot;
  initialChecksSnapshot?: ChecksTabSnapshot;
  initialNotesSnapshot?: NotesTabSnapshot;
}

const TABS: ReadonlyArray<{ id: ReviewTabId; label: string }> = [
  { id: 'changes', label: 'Changes' },
  { id: 'checks', label: 'Checks' },
  { id: 'notes', label: 'Notes' },
];

/** Computes the next tab id for WAI-ARIA tablist keyboard navigation. */
export function nextReviewTabForKey(current: ReviewTabId, key: string): ReviewTabId | null {
  const idx = TABS.findIndex((t) => t.id === current);
  if (idx === -1) return null;
  switch (key) {
    case 'ArrowRight':
      return TABS[(idx + 1) % TABS.length]!.id;
    case 'ArrowLeft':
      return TABS[(idx - 1 + TABS.length) % TABS.length]!.id;
    case 'Home':
      return TABS[0]!.id;
    case 'End':
      return TABS[TABS.length - 1]!.id;
    default:
      return null;
  }
}

/** Right review panel with Changes, Checks, and Notes tabs (§7). */
export function RightPanel({
  workspaceId,
  onClose,
  focusedSessionId,
  onOpenSession,
  client,
  baseBranch,
  initialTab = 'changes',
  initialChangesSnapshot,
  initialChecksSnapshot,
  initialNotesSnapshot,
}: RightPanelProps) {
  const [activeTab, setActiveTab] = useState<ReviewTabId>(initialTab);
  const baseId = useId();
  const tabRefs = useRef<Partial<Record<ReviewTabId, HTMLButtonElement | null>>>({});

  const tabId = (id: ReviewTabId) => `${baseId}-tab-${id}`;
  const panelId = `${baseId}-panel`;

  const handleTabKeyDown = (event: KeyboardEvent<HTMLButtonElement>, currentId: ReviewTabId) => {
    const next = nextReviewTabForKey(currentId, event.key);
    if (!next) return;
    event.preventDefault();
    setActiveTab(next);
    tabRefs.current[next]?.focus();
  };

  return (
    <div data-testid="right-panel" className="flex min-h-0 flex-1 flex-col bg-white text-neutral-950 dark:bg-[#171717] dark:text-[#f0f0f0]">
      <div className="flex h-10 shrink-0 items-center justify-between border-b border-neutral-200 px-2 dark:border-white/[0.07]">
        <div role="tablist" aria-label="Review tabs" className="flex items-center gap-1">
          {TABS.map((tab) => {
            const selected = activeTab === tab.id;
            return (
              <button
                key={tab.id}
                ref={(el) => {
                  tabRefs.current[tab.id] = el;
                }}
                id={tabId(tab.id)}
                type="button"
                role="tab"
                aria-selected={selected}
                aria-controls={panelId}
                tabIndex={selected ? 0 : -1}
                onClick={() => setActiveTab(tab.id)}
                onKeyDown={(e) => handleTabKeyDown(e, tab.id)}
                className={clsx(
                  'rounded-md px-2.5 py-1 text-[12px] font-medium transition-colors',
                  selected
                    ? 'bg-neutral-200/80 text-neutral-950 dark:bg-white/10 dark:text-neutral-50'
                    : 'text-neutral-600 hover:bg-neutral-100 hover:text-neutral-900 dark:text-neutral-400 dark:hover:bg-white/[0.05] dark:hover:text-neutral-200',
                )}
              >
                {tab.label}
              </button>
            );
          })}
        </div>

        {onClose ? (
          <button
            type="button"
            onClick={onClose}
            aria-label="Close review panel"
            className="inline-flex h-7 w-7 items-center justify-center rounded-md text-neutral-500 transition-colors hover:bg-neutral-100 hover:text-neutral-900 dark:text-neutral-400 dark:hover:bg-white/10 dark:hover:text-neutral-100"
          >
            <X size={14} />
          </button>
        ) : null}
      </div>

      <div
        id={panelId}
        role="tabpanel"
        aria-labelledby={tabId(activeTab)}
        className="flex min-h-0 flex-1 flex-col"
      >
        {activeTab === 'changes' ? (
          <ChangesTab
            workspaceId={workspaceId}
            client={client}
            baseBranch={baseBranch}
            initialSnapshot={initialChangesSnapshot}
          />
        ) : activeTab === 'checks' ? (
          <ChecksTab
            workspaceId={workspaceId}
            client={client}
            focusedSessionId={focusedSessionId}
            onOpenSession={onOpenSession}
            initialSnapshot={initialChecksSnapshot}
          />
        ) : (
          <NotesTab
            workspaceId={workspaceId}
            client={client}
            focusedSessionId={focusedSessionId}
            onOpenSession={onOpenSession}
            initialSnapshot={initialNotesSnapshot}
          />
        )}
      </div>
    </div>
  );
}
