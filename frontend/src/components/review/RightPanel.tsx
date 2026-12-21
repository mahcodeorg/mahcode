import { clsx } from 'clsx';
import { X } from 'lucide-react';
import { useState } from 'react';
import type { WorkspaceHttpClient } from '../../api/workspacesHttp';
import { ChangesTab, type ChangesTabSnapshot } from './ChangesTab';
import { ChecksTab, type ChecksTabSnapshot } from './ChecksTab';
import { NotesTab, type NotesTabSnapshot } from './NotesTab';

export type ReviewTabId = 'changes' | 'checks' | 'notes';

export interface RightPanelProps {
  workspaceId: string;
  onClose?: () => void;
  onSendToAgent?: (text: string) => void;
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

/** Right review panel with Changes, Checks, and Notes tabs (§7). */
export function RightPanel({
  workspaceId,
  onClose,
  onSendToAgent,
  client,
  baseBranch,
  initialTab = 'changes',
  initialChangesSnapshot,
  initialChecksSnapshot,
  initialNotesSnapshot,
}: RightPanelProps) {
  const [activeTab, setActiveTab] = useState<ReviewTabId>(initialTab);

  return (
    <div data-testid="right-panel" className="flex min-h-0 flex-1 flex-col bg-white text-neutral-950 dark:bg-[#171717] dark:text-[#f0f0f0]">
      <div className="flex h-10 shrink-0 items-center justify-between border-b border-neutral-200 px-2 dark:border-white/[0.07]">
        <div role="tablist" aria-label="Review tabs" className="flex items-center gap-1">
          {TABS.map((tab) => {
            const selected = activeTab === tab.id;
            return (
              <button
                key={tab.id}
                type="button"
                role="tab"
                aria-selected={selected}
                onClick={() => setActiveTab(tab.id)}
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

      <div role="tabpanel" aria-label={TABS.find((t) => t.id === activeTab)?.label} className="flex min-h-0 flex-1 flex-col">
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
            onSendToAgent={onSendToAgent}
            initialSnapshot={initialChecksSnapshot}
          />
        ) : (
          <NotesTab
            workspaceId={workspaceId}
            client={client}
            onSendToAgent={onSendToAgent}
            initialSnapshot={initialNotesSnapshot}
          />
        )}
      </div>
    </div>
  );
}
