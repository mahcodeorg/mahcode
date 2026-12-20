import { Check, GitBranch, X } from 'lucide-react';
import type { WorkspaceRecord } from '../../api/workspaces';

export interface MoveToWorkspaceMenuProps {
  open: boolean;
  sessionTitle: string;
  currentWorkspaceId: string | null;
  workspaces: readonly WorkspaceRecord[];
  disabled?: boolean;
  onMove: (targetWorkspaceId: string) => void;
  onClose: () => void;
}

/**
 * Modal picker for moving a session to another workspace in the same project (§4.5, E4-X1).
 */
export function MoveToWorkspaceMenu({
  open,
  sessionTitle,
  currentWorkspaceId,
  workspaces,
  disabled = false,
  onMove,
  onClose,
}: MoveToWorkspaceMenuProps) {
  if (!open) return null;

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-label="Move session to workspace"
      onClick={onClose}
      onKeyDown={(e) => {
        if (e.key === 'Escape') {
          e.preventDefault();
          onClose();
        }
      }}
      className="fixed inset-0 z-50 flex items-start justify-center bg-black/40 px-4 pt-[12vh]"
    >
      <div
        onClick={(e) => e.stopPropagation()}
        className="w-full max-w-md overflow-hidden rounded-xl border border-neutral-200 bg-white shadow-[0_10px_24px_rgb(0_0_0_/_0.18)] dark:border-white/10 dark:bg-[#171717]"
      >
        <div className="flex items-start justify-between gap-2 border-b border-neutral-200 px-4 py-3 dark:border-white/[0.07]">
          <div className="min-w-0">
            <h2 className="text-[14px] font-semibold text-neutral-900 dark:text-neutral-100">
              Move session
            </h2>
            <p className="mt-0.5 truncate text-[12px] text-neutral-500 dark:text-neutral-400">
              {sessionTitle}
            </p>
          </div>
          <button
            type="button"
            aria-label="Close"
            onClick={onClose}
            className="shrink-0 rounded-md p-1 text-neutral-400 hover:bg-neutral-100 hover:text-neutral-700 dark:text-neutral-500 dark:hover:bg-white/5 dark:hover:text-neutral-200"
          >
            <X size={14} />
          </button>
        </div>

        <div className="space-y-2 p-3">
          {disabled ? (
            <p className="rounded-lg border border-neutral-200/80 bg-neutral-100/70 px-3 py-2 text-[12px] text-neutral-600 dark:border-white/[0.07] dark:bg-white/[0.04] dark:text-neutral-400">
              Stop the session before moving it.
            </p>
          ) : null}

          {workspaces.length === 0 ? (
            <div className="px-2 py-6 text-center text-[12px] text-neutral-500 dark:text-neutral-400">
              No workspaces available
            </div>
          ) : (
            <div className="max-h-72 space-y-1 overflow-y-auto">
              {workspaces.map((ws) => {
                const isCurrent = ws.id === currentWorkspaceId;
                const isDisabled = disabled || isCurrent;
                const label = ws.display_name ?? ws.name;
                const branch = ws.git?.branch ?? null;
                return (
                  <button
                    key={ws.id}
                    type="button"
                    disabled={isDisabled}
                    aria-current={isCurrent ? 'true' : undefined}
                    onClick={() => {
                      if (!isDisabled) onMove(ws.id);
                    }}
                    className={`flex w-full items-center justify-between gap-2 rounded-lg border px-3 py-2 text-left transition-colors ${
                      isCurrent
                        ? 'border-neutral-200 bg-neutral-100/80 text-neutral-700 dark:border-white/10 dark:bg-white/[0.05] dark:text-neutral-300'
                        : 'border-transparent text-neutral-800 hover:border-neutral-200 hover:bg-neutral-50 disabled:cursor-not-allowed disabled:opacity-50 dark:text-neutral-200 dark:hover:border-white/10 dark:hover:bg-white/[0.04]'
                    }`}
                  >
                    <div className="min-w-0 flex-1">
                      <div className="flex items-center gap-1.5">
                        <span className="truncate text-[13px] font-medium">{label}</span>
                        {ws.kind === 'primary' ? (
                          <span className="shrink-0 rounded bg-neutral-200/80 px-1.5 py-0.5 text-[10px] font-medium text-neutral-600 dark:bg-white/10 dark:text-neutral-300">
                            primary
                          </span>
                        ) : null}
                      </div>
                      {branch ? (
                        <div className="mt-0.5 flex items-center gap-1 text-[11px] text-neutral-500 dark:text-neutral-400">
                          <GitBranch size={11} className="shrink-0" />
                          <span className="truncate font-mono">{branch}</span>
                        </div>
                      ) : null}
                    </div>
                    {isCurrent ? (
                      <Check
                        size={14}
                        aria-hidden="true"
                        className="shrink-0 text-neutral-600 dark:text-neutral-300"
                      />
                    ) : null}
                  </button>
                );
              })}
            </div>
          )}

          <div className="flex items-center justify-end border-t border-neutral-200/70 pt-2 dark:border-white/[0.06]">
            <button
              type="button"
              onClick={onClose}
              className="rounded-lg border border-neutral-200 bg-white px-3 py-1.5 text-[13px] font-medium text-neutral-700 hover:bg-neutral-100 dark:border-white/10 dark:bg-transparent dark:text-neutral-300 dark:hover:bg-white/5"
            >
              Cancel
            </button>
          </div>
        </div>
      </div>
    </div>
  );
}
