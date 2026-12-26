// The full-width "Model" control of a utility section: the picker, and beside
// it the way back to no choice.

import { X } from 'lucide-react';
import type { ModelInfo } from '../../api/types';
import { ModelPicker } from '../session/ModelPicker';

export function ModelControl({
  groupLabel,
  models,
  value,
  emptyLabel,
  clearText,
  clearLabel,
  disabled,
  onChange,
}: {
  /** Names the control for screen readers, e.g. "General model". */
  groupLabel: string;
  models: ModelInfo[];
  value: string | null;
  emptyLabel: string;
  clearText: string;
  clearLabel?: string;
  disabled?: boolean;
  onChange: (model: string | null) => void;
}) {
  return (
    <div role="group" aria-label={groupLabel} className="min-w-0">
      <span aria-hidden="true" className="mb-1 block text-2xs font-medium uppercase tracking-[0.06em] text-muted">
        Model
      </span>
      <div className="flex flex-wrap items-stretch overflow-hidden rounded-lg border border-input-border bg-raised/60 focus-within:border-accent">
        <ModelPicker
          models={models}
          value={value}
          onChange={onChange}
          placement="down"
          nativeOnly
          emptyLabel={emptyLabel}
          disabled={disabled}
          className="flex-[1_1_10rem] [&>button]:min-h-[44px] [&>button]:w-full [&>button]:rounded-none [&>button]:px-3 [&>button]:text-left [&>button]:font-medium [&>button]:text-fg [&>button]:focus-visible:ring-2 [&>button]:focus-visible:ring-inset [&>button]:focus-visible:ring-accent [&>button>svg:last-child]:ml-auto"
        />
        {value && (
          <button
            type="button"
            disabled={disabled}
            aria-label={clearLabel}
            onClick={() => onChange(null)}
            className="flex min-h-[44px] flex-[0_0_auto] items-center justify-center gap-1 border-l border-input-border px-3 text-xs text-muted hover:bg-fg/[0.07] hover:text-fg focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-accent disabled:opacity-50"
          >
            <X aria-hidden="true" className="h-3.5 w-3.5" />
            {clearText}
          </button>
        )}
      </div>
    </div>
  );
}
