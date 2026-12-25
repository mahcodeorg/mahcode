export interface BelongsToFieldProps {
  id: string;
  value: string;
  onChange: (value: string) => void;
  disabled?: boolean;
  inputClass: string;
  labelClass: string;
}

/** Who a personal bot belongs to: how other bots know whom to message. */
export function BelongsToField({ id, value, onChange, disabled, inputClass, labelClass }: BelongsToFieldProps) {
  return (
    <div>
      <label htmlFor={id} className={labelClass}>
        Who it belongs to <span className="font-normal text-faint">(optional)</span>
      </label>
      <input
        id={id}
        type="text"
        value={value}
        onChange={(event) => onChange(event.target.value)}
        placeholder="Dad, Mum, Polina…"
        maxLength={40}
        disabled={disabled}
        className={inputClass}
      />
      <p className="mt-1 text-[11px] text-faint">Other personal bots use it to know whom to message.</p>
    </div>
  );
}
