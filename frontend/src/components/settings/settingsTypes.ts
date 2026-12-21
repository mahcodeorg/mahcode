import type { UiStateSync } from '../../workspace/useUiStateSync';

/** The slice of the daemon-synced UI state that settings pages read and write. */
export type UiPrefsAccess = Pick<UiStateSync, 'prefs' | 'update'>;
