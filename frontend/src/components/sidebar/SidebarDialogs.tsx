import { Trash2 } from 'lucide-react';
import { useState, type FormEvent } from 'react';
import type { WorkspaceRecord } from '../../api/workspaces';
import { Button, Spinner, inputClass } from '../ui/primitives';
import { Sheet } from '../ui/Sheet';
import {
  isDirtyWorkspaceError,
  type DeleteWorkspaceFailure,
  type DeleteWorkspaceOptions,
} from './sidebarActions';

/** Single-field prompt (rename, edit note). Submitting an unchanged value just closes. */
export function TextPromptDialog({
  title,
  label,
  initial,
  placeholder,
  allowEmpty = false,
  submitLabel = 'Save',
  onCancel,
  onSubmit,
}: {
  title: string;
  label: string;
  initial: string;
  placeholder?: string;
  allowEmpty?: boolean;
  submitLabel?: string;
  onCancel: () => void;
  onSubmit: (value: string) => void;
}) {
  const [value, setValue] = useState(initial);
  const trimmed = value.trim();
  const canSubmit = allowEmpty || trimmed.length > 0;
  const submit = (event?: FormEvent) => {
    event?.preventDefault();
    if (!canSubmit) return;
    if (trimmed !== initial.trim()) onSubmit(trimmed);
    onCancel();
  };
  return (
    <Sheet
      title={title}
      onClose={onCancel}
      footer={
        <div className="flex justify-end gap-2">
          <Button variant="ghost" onClick={onCancel}>
            Cancel
          </Button>
          <Button variant="primary" onClick={() => submit()} disabled={!canSubmit}>
            {submitLabel}
          </Button>
        </div>
      }
    >
      <form onSubmit={submit}>
        <label className="block">
          <span className="mb-1.5 block text-sm font-medium text-fg">{label}</span>
          <input
            type="text"
            value={value}
            onChange={(e) => setValue(e.target.value)}
            placeholder={placeholder}
            autoFocus
            className={inputClass}
          />
        </label>
      </form>
    </Sheet>
  );
}

/** Confirm deleting a managed workspace; dirty worktrees offer a second-step force delete. */
export function DeleteWorkspaceDialog({
  workspace,
  onCancel,
  onConfirm,
}: {
  workspace: WorkspaceRecord;
  onCancel: () => void;
  /** Resolves to an error message / failure object, or null when deleted. */
  onConfirm: (options?: DeleteWorkspaceOptions) => Promise<DeleteWorkspaceFailure | null>;
}) {
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [needsForce, setNeedsForce] = useState(false);
  const confirm = async (force: boolean) => {
    setPending(true);
    setError(null);
    const failure = await onConfirm({ force });
    if (failure === null) {
      onCancel();
      return;
    }
    const message = typeof failure === 'string' ? failure : failure.message;
    const dirty = isDirtyWorkspaceError(failure);
    if (dirty) setNeedsForce(true);
    setError(message);
    setPending(false);
  };
  return (
    <Sheet
      title="Delete workspace"
      onClose={onCancel}
      footer={
        <div className="flex justify-end gap-2">
          <Button variant="ghost" onClick={onCancel} disabled={pending}>
            Cancel
          </Button>
          <Button
            variant="danger"
            onClick={() => void confirm(needsForce)}
            disabled={pending}
            autoFocus
          >
            {pending ? <Spinner className="h-4 w-4" /> : <Trash2 className="h-4 w-4" />}{' '}
            {needsForce ? 'Force delete' : 'Delete'}
          </Button>
        </div>
      }
    >
      <p className="text-sm">
        Delete <span className="font-medium">&lsquo;{workspace.display_name || workspace.name}&rsquo;</span>? Its worktree is removed from disk and
        its sessions move to the primary workspace.
      </p>
      {needsForce ? (
        <div role="alert" className="mt-3 rounded-lg border border-danger/30 bg-danger/5 p-3 text-xs text-danger">
          <p className="font-medium">This worktree has modified or untracked files.</p>
          <p className="mt-1">
            Force deleting will permanently discard those uncommitted changes and remove the worktree and its branch.
          </p>
          {error ? <p className="mt-2 font-mono text-[11px] opacity-80 break-words">{error}</p> : null}
        </div>
      ) : error ? (
        <p role="alert" className="mt-3 rounded-lg border border-danger/30 bg-danger/5 p-3 text-xs text-danger">
          {error}
        </p>
      ) : null}
    </Sheet>
  );
}
