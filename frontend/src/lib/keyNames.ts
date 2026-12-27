// Key names follow the system of the browser, not of the server.

import { isApplePlatform } from '../components/layout/sidebar/serverTabModel';

/** "⌘K" on Apple systems, "Ctrl+K" elsewhere. */
export function paletteKeys(mac = isApplePlatform()): string {
  return mac ? '⌘K' : 'Ctrl+K';
}

export function sendKeys(mac = isApplePlatform()): string {
  return mac ? 'Cmd+Enter' : 'Ctrl+Enter';
}
