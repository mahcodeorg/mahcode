// Lets any screen ask for the first-launch flow to be opened again.

import { useEffect } from 'react';

const EVENT = 'mahcode:open-setup';

export function requestSetup(): void {
  window.dispatchEvent(new CustomEvent(EVENT));
}

export function useSetupRequests(open: () => void): void {
  useEffect(() => {
    window.addEventListener(EVENT, open);
    return () => window.removeEventListener(EVENT, open);
  }, [open]);
}
