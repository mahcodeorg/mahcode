import { useCallback, type Dispatch, type SetStateAction } from 'react';
import type { PanelPrefs } from '../api/uiState';
import type { UiStateSync } from './useUiStateSync';

/** Panel prefs plus the sidebar / review-panel toggles (drawer on phones). */
export function useShellPanels(ui: UiStateSync, desktop: boolean, setDrawerOpen: Dispatch<SetStateAction<boolean>>) {
  const panels: PanelPrefs = ui.prefs.panels;
  const toggleSidebar = useCallback(
    () => (desktop ? ui.update({ prefs: { panels: { sidebar_open: !panels.sidebar_open } } }) : setDrawerOpen((o) => !o)),
    [desktop, ui, panels.sidebar_open, setDrawerOpen],
  );
  const toggleRightPanel = useCallback(
    () => ui.update({ prefs: { panels: { right_panel_open: !panels.right_panel_open } } }),
    [ui, panels.right_panel_open],
  );
  return { panels, toggleSidebar, toggleRightPanel };
}
