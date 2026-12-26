// How General and Private look wherever they appear.

import { Lock, Zap, type LucideIcon } from 'lucide-react';
import type { UtilitySection } from '../../api/utilityModels';

export const SECTION_ICON: Record<UtilitySection, LucideIcon> = { general: Zap, private: Lock };

/** Tinted background and foreground, as on the settings nav tiles. */
export const SECTION_TINT: Record<UtilitySection, string> = {
  general: 'bg-sky-500/15 text-sky-700 ring-sky-500/25 dark:text-sky-300',
  private: 'bg-violet-500/15 text-violet-700 ring-violet-500/25 dark:text-violet-300',
};

export function SectionTile({ section, className = 'h-9 w-9' }: { section: UtilitySection; className?: string }) {
  const Icon = SECTION_ICON[section];
  return (
    <span
      aria-hidden="true"
      data-section-tile={section}
      className={`inline-flex shrink-0 items-center justify-center rounded-[10px] ring-1 ${SECTION_TINT[section]} ${className}`}
    >
      <Icon className="h-1/2 w-1/2" />
    </span>
  );
}
