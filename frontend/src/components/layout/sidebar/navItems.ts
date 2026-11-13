// Data-driven primary navigation at the top of the sidebar. New destinations
// (e.g. Automations, the scheduler) slot in as another entry; entries behind a
// feature toggle stay hidden until it is switched on.

import { CalendarClock, Plus, Search, type LucideIcon } from 'lucide-react';
import type { Features } from '../../../lib/features';

export type PrimaryNavId = 'new' | 'search' | 'automations';

export interface PrimaryNavItem {
  id: PrimaryNavId;
  icon: LucideIcon;
  label: string;
  onClick: () => void;
  visible: boolean;
}

export interface PrimaryNavInput {
  features: Features;
  onNew: () => void;
  onSearch: () => void;
  onAutomations: () => void;
}

/** Every primary-nav entry in display order, including hidden ones. */
export function primaryNavItems({ features, onNew, onSearch, onAutomations }: PrimaryNavInput): PrimaryNavItem[] {
  return [
    { id: 'new', icon: Plus, label: 'New conversation', onClick: onNew, visible: true },
    { id: 'search', icon: Search, label: 'Search', onClick: onSearch, visible: true },
    { id: 'automations', icon: CalendarClock, label: 'Automations', onClick: onAutomations, visible: features.automations },
  ];
}

/** The entries to render. */
export function visibleNavItems(input: PrimaryNavInput): PrimaryNavItem[] {
  return primaryNavItems(input).filter((item) => item.visible);
}
