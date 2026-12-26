// General or Private as a two-option switch of native radios.

import { useId } from 'react';
import { SECTION_LABEL, type UtilitySection } from '../../api/utilityModels';
import { SECTION_ICON, SECTION_TINT } from './sectionIdentity';

export function SectionSwitch({
  label,
  value,
  disabled,
  onChange,
}: {
  label: string;
  value: UtilitySection;
  disabled?: boolean;
  onChange: (section: UtilitySection) => void;
}) {
  const name = useId();
  return (
    <div role="radiogroup" aria-label={label} className="grid w-full grid-cols-2 gap-1 rounded-xl bg-raised p-1 sm:w-64">
      {(['general', 'private'] as const).map((section) => {
        const Icon = SECTION_ICON[section];
        const selected = value === section;
        return (
          <label
            key={section}
            className={`flex min-h-[44px] cursor-pointer items-center justify-center gap-1.5 rounded-lg px-2 text-[13px] ring-1 has-[:disabled]:cursor-default has-[:disabled]:opacity-50 has-[:focus-visible]:ring-2 has-[:focus-visible]:ring-accent can-hover:min-h-[32px] ${
              selected ? `font-medium ${SECTION_TINT[section]}` : 'text-muted ring-transparent hover:text-fg'
            }`}
          >
            <input
              type="radio"
              className="sr-only"
              name={name}
              value={section}
              checked={selected}
              disabled={disabled}
              onChange={() => onChange(section)}
            />
            <Icon aria-hidden="true" className="h-3.5 w-3.5 shrink-0" />
            {SECTION_LABEL[section]}
          </label>
        );
      })}
    </div>
  );
}
