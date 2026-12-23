/** Where a dragged row will land. */
export function ReorderDropLine({ place }: { place: 'before' | 'after' }) {
  return (
    <span
      aria-hidden
      data-testid="reorder-drop-line"
      data-place={place}
      className={`pointer-events-none absolute inset-x-1 z-20 h-0.5 rounded-full bg-accent ${
        place === 'before' ? '-top-px' : '-bottom-px'
      }`}
    />
  );
}
