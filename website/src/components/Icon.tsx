import type { LucideIcon } from 'lucide-react';

/** A decorative line icon (Lucide, the set the app uses). The text beside it says it all. */
export function Icon({ of: Glyph, size = 32 }: { of: LucideIcon; size?: number }) {
  return <Glyph className="icon" size={size} strokeWidth={1.5} aria-hidden="true" focusable="false" />;
}
