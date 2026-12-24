export interface DeleteFolderChoiceProps {
  folder: string;
  /** False for a folder that existed before the bot: it is never deleted. */
  canDelete: boolean;
  checked: boolean;
  onChange: (next: boolean) => void;
  disabled?: boolean;
}

/** Says what happens to a personal bot's folder before it is deleted. */
export function DeleteFolderChoice({ folder, canDelete, checked, onChange, disabled }: DeleteFolderChoiceProps) {
  return (
    <div className="space-y-1.5 text-[12px] text-muted">
      <p className="break-all">
        {checked ? 'The folder and every file in it will be deleted: ' : 'Its files are kept in: '}
        <code className="text-fg">{folder}</code>
      </p>
      {canDelete ? (
        <label className="flex cursor-pointer items-center gap-2 text-fg">
          <input
            type="checkbox"
            checked={checked}
            disabled={disabled}
            onChange={(e) => onChange(e.target.checked)}
            className="accent-[rgb(var(--danger))]"
          />
          Also delete the folder and its files
        </label>
      ) : (
        <p>This folder existed before the bot, so it is not deleted.</p>
      )}
    </div>
  );
}
