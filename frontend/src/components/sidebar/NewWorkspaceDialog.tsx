import { Loader2, X } from 'lucide-react';
import { useEffect, useState, type FormEvent } from 'react';
import type { CreateWorkspaceRequest } from '../../api/workspaces';

export interface NewWorkspaceDialogProject {
  id: string;
  name: string;
}

export interface NewWorkspaceDialogProps {
  open: boolean;
  projects?: readonly NewWorkspaceDialogProject[];
  selectedProjectId?: string;
  fixedProjectLabel?: string;
  defaultBaseRef?: string;
  pending?: boolean;
  error?: string | null;
  onSubmit: (request: CreateWorkspaceRequest, projectId: string) => void | Promise<void>;
  onCancel: () => void;
}

const INPUT_CLASS =
  'w-full rounded-lg border border-input-border bg-surface px-2.5 py-1.5 text-[13px] text-fg placeholder:text-faint focus:border-faint focus:outline-none';

const LABEL_CLASS = 'mb-1 block text-[11px] font-medium text-muted';

/**
 * Modal dialog for creating a managed workspace (§5.5).
 * Matches the neutral greyscale palette of `WorkspaceCard` and `CommandPalette`.
 */
export function NewWorkspaceDialog({
  open,
  projects = [],
  selectedProjectId,
  fixedProjectLabel,
  defaultBaseRef = '',
  pending = false,
  error = null,
  onSubmit,
  onCancel,
}: NewWorkspaceDialogProps) {
  const initialProjectId = selectedProjectId ?? projects[0]?.id ?? '';
  const [projectId, setProjectId] = useState(initialProjectId);
  const [name, setName] = useState('');
  const [branch, setBranch] = useState('');
  const [baseRef, setBaseRef] = useState(defaultBaseRef);
  const [note, setNote] = useState('');

  useEffect(() => {
    if (open) {
      setProjectId(selectedProjectId ?? projects[0]?.id ?? '');
      setName('');
      setBranch('');
      setBaseRef(defaultBaseRef);
      setNote('');
    }
  }, [open, selectedProjectId, projects, defaultBaseRef]);

  if (!open) return null;

  const handleSubmit = (e: FormEvent<HTMLFormElement>) => {
    e.preventDefault();
    if (pending) return;
    const request: CreateWorkspaceRequest = {};
    const trimmedName = name.trim();
    const trimmedBranch = branch.trim();
    const trimmedBase = baseRef.trim();
    const trimmedNote = note.trim();
    if (trimmedName) request.name = trimmedName;
    if (trimmedBranch) request.branch = trimmedBranch;
    if (trimmedBase) request.base_ref = trimmedBase;
    if (trimmedNote) request.note = trimmedNote;
    void onSubmit(request, projectId);
  };

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-label="New workspace"
      onClick={onCancel}
      onKeyDown={(e) => {
        if (e.key === 'Escape' && !pending) {
          e.preventDefault();
          onCancel();
        }
      }}
      className="kb-dialog fixed inset-0 z-50 flex items-start justify-center bg-black/40 px-4 pt-[12vh]"
    >
      <div
        onClick={(e) => e.stopPropagation()}
        className="kb-max w-full max-w-md overflow-y-auto rounded-xl border border-border/60 bg-panel shadow-floating"
      >
        <div className="flex items-center justify-between border-b border-border px-4 py-3">
          <h2 className="text-[14px] font-semibold text-fg">
            New workspace
          </h2>
          <button
            type="button"
            aria-label="Close"
            onClick={onCancel}
            disabled={pending}
            className="rounded-md p-1 text-faint hover:bg-fg/5 hover:text-fg disabled:opacity-50"
          >
            <X size={14} />
          </button>
        </div>

        <form onSubmit={handleSubmit} className="space-y-3 p-4">
          <div>
            <label htmlFor="new-ws-project" className={LABEL_CLASS}>
              Project
            </label>
            {fixedProjectLabel ? (
              <div
                id="new-ws-project"
                className="rounded-lg border border-border bg-fg/10 px-2.5 py-1.5 text-[13px] font-medium text-muted"
              >
                {fixedProjectLabel}
              </div>
            ) : (
              <select
                id="new-ws-project"
                value={projectId}
                onChange={(e) => setProjectId(e.target.value)}
                disabled={pending}
                className={INPUT_CLASS}
              >
                {projects.map((project) => (
                  <option key={project.id} value={project.id}>
                    {project.name}
                  </option>
                ))}
              </select>
            )}
          </div>

          <div>
            <label htmlFor="new-ws-name" className={LABEL_CLASS}>
              Name <span className="font-normal text-faint">(optional)</span>
            </label>
            <input
              id="new-ws-name"
              type="text"
              value={name}
              onChange={(e) => setName(e.target.value)}
              placeholder="Auto-generated slug"
              disabled={pending}
              autoFocus
              className={INPUT_CLASS}
            />
          </div>

          <div>
            <label htmlFor="new-ws-branch" className={LABEL_CLASS}>
              Branch <span className="font-normal text-faint">(optional)</span>
            </label>
            <input
              id="new-ws-branch"
              type="text"
              value={branch}
              onChange={(e) => setBranch(e.target.value)}
              placeholder="mahcode/<name>"
              disabled={pending}
              className={`${INPUT_CLASS} font-mono`}
            />
          </div>

          <div>
            <label htmlFor="new-ws-base-ref" className={LABEL_CLASS}>
              Base ref <span className="font-normal text-faint">(optional)</span>
            </label>
            <input
              id="new-ws-base-ref"
              type="text"
              value={baseRef}
              onChange={(e) => setBaseRef(e.target.value)}
              placeholder="origin/HEAD"
              disabled={pending}
              className={`${INPUT_CLASS} font-mono`}
            />
          </div>

          <div>
            <label htmlFor="new-ws-note" className={LABEL_CLASS}>
              Note <span className="font-normal text-faint">(optional)</span>
            </label>
            <input
              id="new-ws-note"
              type="text"
              value={note}
              onChange={(e) => setNote(e.target.value)}
              placeholder="Short workspace note"
              disabled={pending}
              className={INPUT_CLASS}
            />
          </div>

          {error ? (
            <div
              role="alert"
              className="rounded-lg border border-danger/30 bg-danger/10 px-3 py-2 text-[12px] text-danger"
            >
              {error}
            </div>
          ) : null}

          <div className="flex items-center justify-end gap-2 pt-1">
            <button
              type="button"
              onClick={onCancel}
              disabled={pending}
              className="rounded-lg border border-border bg-surface px-3 py-1.5 text-[13px] font-medium text-fg hover:bg-fg/5 disabled:opacity-50"
            >
              Cancel
            </button>
            <button
              type="submit"
              disabled={pending}
              className="inline-flex items-center gap-1.5 rounded-lg bg-neutral-900 px-3 py-1.5 text-[13px] font-medium text-white hover:bg-fg/10 disabled:opacity-60"
            >
              {pending ? <Loader2 size={14} className="animate-spin" /> : null}
              Create workspace
            </button>
          </div>
        </form>
      </div>
    </div>
  );
}
