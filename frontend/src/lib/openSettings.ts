// Ask the shell to open a settings section, from anywhere below it.

import { useEffect } from 'react';
import type { SettingsSectionId } from '../components/settings/settingsNav';

const EVENT = 'mahcode:open-settings';

export function openSettingsSection(section: SettingsSectionId): void {
  window.dispatchEvent(new CustomEvent<SettingsSectionId>(EVENT, { detail: section }));
}

export function useOpenSettingsRequests(open: (section: SettingsSectionId) => void): void {
  useEffect(() => {
    const listener = (event: Event) => open((event as CustomEvent<SettingsSectionId>).detail);
    window.addEventListener(EVENT, listener);
    return () => window.removeEventListener(EVENT, listener);
  }, [open]);
}
