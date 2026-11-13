import { TTL_PRESETS, TTL_UNIT_SECONDS, isTtlPreset, partsToTtl, ttlToParts, type TtlUnit } from '../../lib/automations/ttl';
import { useState } from 'react';
import { Chip } from '../ui/Segmented';
import { Switch } from '../ui/Switch';
import { fieldClass } from './formParts';

/** "Auto-delete sessions" toggle + preset chips + custom duration. */
export function TtlField({
  enabled,
  seconds,
  onChange,
  error,
}: {
  enabled: boolean;
  seconds: number;
  onChange: (enabled: boolean, seconds: number) => void;
  error?: string;
}) {
  const [custom, setCustom] = useState(() => !isTtlPreset(seconds));
  const parts = ttlToParts(seconds);
  const [value, setValue] = useState(String(parts.value));
  const [unit, setUnit] = useState<TtlUnit>(parts.unit);

  const setCustomValue = (nextValue: string, nextUnit: TtlUnit) => {
    setValue(nextValue);
    setUnit(nextUnit);
    const n = Number(nextValue);
    onChange(true, nextValue.trim() === '' || !Number.isFinite(n) ? Number.NaN : partsToTtl(n, nextUnit));
  };

  return (
    <div>
      <div className="flex items-start justify-between gap-3">
        <div className="min-w-0">
          <div className="text-[13px] font-medium">Auto-delete sessions</div>
          <p className="text-[12px] text-muted">Each run&rsquo;s session is deleted after this long without activity.</p>
        </div>
        <Switch checked={enabled} onChange={(on) => onChange(on, seconds)} label="Auto-delete sessions" />
      </div>
      {enabled && (
        <div className="mt-2.5 space-y-2.5">
          <div className="flex flex-wrap gap-1.5" role="radiogroup" aria-label="Delete after">
            {TTL_PRESETS.map((preset) => (
              <Chip
                key={preset.seconds}
                role="radio"
                selected={!custom && seconds === preset.seconds}
                onClick={() => {
                  setCustom(false);
                  onChange(true, preset.seconds);
                }}
              >
                {preset.label}
              </Chip>
            ))}
            <Chip
              role="radio"
              selected={custom}
              onClick={() => {
                setCustom(true);
                const p = ttlToParts(Number.isFinite(seconds) ? seconds : 3600);
                setCustomValue(String(p.value), p.unit);
              }}
            >
              Custom
            </Chip>
          </div>
          {custom && (
            <div className="flex max-w-xs gap-2">
              <input
                type="number"
                inputMode="numeric"
                min={1}
                aria-label="Delete after (amount)"
                className={`${fieldClass} w-24`}
                value={value}
                onChange={(e) => setCustomValue(e.target.value, unit)}
              />
              <select aria-label="Delete after (unit)" className={fieldClass} value={unit} onChange={(e) => setCustomValue(value, e.target.value as TtlUnit)}>
                {(Object.keys(TTL_UNIT_SECONDS) as TtlUnit[]).map((u) => (
                  <option key={u} value={u}>
                    {u}
                  </option>
                ))}
              </select>
            </div>
          )}
          {error ? (
            <p className="text-[12px] text-danger" role="alert">
              {error}
            </p>
          ) : (
            custom && <p className="text-[12px] text-muted">Between 5 minutes and 90 days.</p>
          )}
        </div>
      )}
    </div>
  );
}
