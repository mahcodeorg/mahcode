import { useCallback, useState } from 'react';

/** Open/closed state of the phone drawer, the palette and the create dialog. */
export function useShellOverlays() {
  const [drawerOpen, setDrawerOpen] = useState(false);
  const closeDrawer = useCallback(() => setDrawerOpen(false), []);
  const [paletteOpen, setPaletteOpen] = useState(false);
  const [creating, setCreating] = useState<null | 'session' | 'project'>(null);
  return { drawerOpen, setDrawerOpen, closeDrawer, paletteOpen, setPaletteOpen, creating, setCreating };
}
