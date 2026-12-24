// Opens and closes an Overview card without making what is below it jump.

import { clsx } from 'clsx';
import { useEffect, useState, type ReactNode } from 'react';

/** The open and close transition. */
const SLIDE_MS = 300;

/** Mounted closed and opened a frame later, and kept until it has closed. */
export function SlideIn({ visible, children }: { visible: boolean; children: ReactNode }) {
  const [mounted, setMounted] = useState(visible);
  const [open, setOpen] = useState(visible);
  useEffect(() => {
    if (visible) {
      setMounted(true);
      const frame = requestAnimationFrame(() => setOpen(true));
      return () => cancelAnimationFrame(frame);
    }
    setOpen(false);
    const timer = setTimeout(() => setMounted(false), SLIDE_MS);
    return () => clearTimeout(timer);
  }, [visible]);

  if (!mounted && !visible) return null;
  return (
    <div
      className={clsx(
        'grid transition-[grid-template-rows,opacity] duration-300 ease-out motion-reduce:transition-none',
        open ? 'grid-rows-[1fr] opacity-100' : 'grid-rows-[0fr] opacity-0',
      )}
    >
      <div className="min-h-0 overflow-hidden">{children}</div>
    </div>
  );
}
