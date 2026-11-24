// Persisted client-side application settings (theme, text size, composer).

import { useSyncExternalStore } from 'react';
import { browserStore, type KeyValueStore } from './servers';

export type ThemePreference = 'system' | 'light' | 'dark';
export type FontSizePreference = 'compact' | 'default' | 'large';

export interface AppSettings {
  theme: ThemePreference;
  fontSize: FontSizePreference;
  sendOnEnter: boolean;
}

export const SETTINGS_KEY = 'mahcode.settings.v1';

export const DEFAULT_SETTINGS: AppSettings = {
  theme: 'system',
  fontSize: 'default',
  sendOnEnter: true,
};

const FONT_SIZE_PX: Record<FontSizePreference, string> = {
  compact: '14px',
  default: '15px',
  large: '16px',
};

const listeners = new Set<() => void>();
let cachedSettings: AppSettings | null = null;

function isTheme(v: unknown): v is ThemePreference {
  return v === 'system' || v === 'light' || v === 'dark';
}

function isFontSize(v: unknown): v is FontSizePreference {
  return v === 'compact' || v === 'default' || v === 'large';
}

export function loadAppSettings(store: KeyValueStore | null): AppSettings {
  try {
    const raw = store?.getItem(SETTINGS_KEY);
    if (!raw) return DEFAULT_SETTINGS;
    const parsed = JSON.parse(raw) as Partial<AppSettings>;
    return {
      theme: isTheme(parsed.theme) ? parsed.theme : DEFAULT_SETTINGS.theme,
      fontSize: isFontSize(parsed.fontSize) ? parsed.fontSize : DEFAULT_SETTINGS.fontSize,
      sendOnEnter: typeof parsed.sendOnEnter === 'boolean' ? parsed.sendOnEnter : DEFAULT_SETTINGS.sendOnEnter,
    };
  } catch {
    return DEFAULT_SETTINGS;
  }
}

export function saveAppSettings(store: KeyValueStore | null, settings: AppSettings): void {
  try {
    store?.setItem(SETTINGS_KEY, JSON.stringify(settings));
  } catch {
    /* storage unavailable */
  }
}

/** Apply theme and base font size to `document.documentElement`. */
export function applyAppSettings(settings: AppSettings): void {
  if (typeof document === 'undefined') return;
  const root = document.documentElement;
  if (settings.theme === 'system') {
    delete root.dataset.theme;
  } else {
    root.dataset.theme = settings.theme;
  }
  root.style.setProperty('--app-font-size', FONT_SIZE_PX[settings.fontSize]);
}

export function getAppSettings(): AppSettings {
  if (!cachedSettings) {
    cachedSettings = loadAppSettings(browserStore());
  }
  return cachedSettings;
}

export function updateAppSettings(patch: Partial<AppSettings>): AppSettings {
  const next: AppSettings = { ...getAppSettings(), ...patch };
  cachedSettings = next;
  saveAppSettings(browserStore(), next);
  applyAppSettings(next);
  for (const listener of listeners) listener();
  return next;
}

export function subscribeAppSettings(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

export function useAppSettings(): AppSettings {
  return useSyncExternalStore(subscribeAppSettings, getAppSettings, () => DEFAULT_SETTINGS);
}
