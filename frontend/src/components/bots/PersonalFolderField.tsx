export interface PersonalFolderFieldProps {
  /** Null makes a new folder; otherwise the path of an existing one. */
  value: string | null;
  onChange: (next: string | null) => void;
  disabled?: boolean;
  /** An example path that fits the server. */
  example?: string;
}

/** Where a new personal bot keeps its files. */
export function PersonalFolderField({ value, onChange, disabled, example }: PersonalFolderFieldProps) {
  const existing = value !== null;
  return (
    <fieldset disabled={disabled} className="space-y-1.5">
      <legend className="mb-1 text-[11px] font-medium text-muted">Folder</legend>
      <label className="flex cursor-pointer items-center gap-2 text-[12.5px] text-fg">
        <input
          type="radio"
          name="bot-folder"
          checked={!existing}
          onChange={() => onChange(null)}
          className="accent-[rgb(var(--accent))]"
        />
        <span>
          Make a new folder in <code className="text-[11.5px]">mahcode-bots</code> in your home folder
        </span>
      </label>
      <label className="flex cursor-pointer items-center gap-2 text-[12.5px] text-fg">
        <input
          type="radio"
          name="bot-folder"
          checked={existing}
          onChange={() => onChange('')}
          className="accent-[rgb(var(--accent))]"
        />
        Use an existing folder
      </label>
      {existing ? (
        <input
          type="text"
          aria-label="Existing folder path"
          value={value}
          onChange={(e) => onChange(e.target.value)}
          placeholder={example}
          spellCheck={false}
          className="w-full rounded-lg border border-input-border bg-surface px-2.5 py-1.5 text-[13px] text-fg placeholder:text-faint focus:border-accent/70 focus:outline-none"
        />
      ) : null}
    </fieldset>
  );
}
