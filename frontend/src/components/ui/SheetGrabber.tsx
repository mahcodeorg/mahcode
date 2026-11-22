import { clsx } from 'clsx';

/** Drag handle on top of a mobile bottom sheet: hints swipe-down to close. */
export function SheetGrabber({ className }: { className?: string }) {
  return (
    <div className={clsx('flex shrink-0 justify-center pt-2 pb-1', className)} aria-hidden data-sheet-grabber>
      <div className="h-1 w-9 rounded-full bg-fg/25" />
    </div>
  );
}
