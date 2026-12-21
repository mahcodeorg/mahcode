import { useCallback, useEffect, useRef, useState } from 'react';
import { DEFAULT_SECTION, parseSettingsHash, settingsHash, type SettingsSectionId } from './settingsNav';

function replaceHash(hash: string): void {
  try {
    window.history.replaceState(null, '', hash);
  } catch {
    /* sandboxed contexts may block history access */
  }
}

/**
 * Active settings section, mirrored in the URL hash (`#/settings/<section>`)
 * while the module is open. The previous hash is restored on close.
 */
export function useSettingsSection(initial?: SettingsSectionId): [SettingsSectionId, (id: SettingsSectionId) => void] {
  const previousHash = useRef<string | null>(null);
  const [section, setSection] = useState<SettingsSectionId>(() => {
    if (typeof window === 'undefined') return initial ?? DEFAULT_SECTION;
    return initial ?? parseSettingsHash(window.location.hash) ?? DEFAULT_SECTION;
  });

  useEffect(() => {
    previousHash.current = parseSettingsHash(window.location.hash) ? '#/' : window.location.hash || '#/';
    const onHash = () => {
      const id = parseSettingsHash(window.location.hash);
      if (id) setSection(id);
    };
    window.addEventListener('hashchange', onHash);
    return () => {
      window.removeEventListener('hashchange', onHash);
      if (parseSettingsHash(window.location.hash)) replaceHash(previousHash.current ?? '#/');
    };
  }, []);

  useEffect(() => {
    replaceHash(settingsHash(section));
  }, [section]);

  return [section, useCallback((id) => setSection(id), [])];
}
