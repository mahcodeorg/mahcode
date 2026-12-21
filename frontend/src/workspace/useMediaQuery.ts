import { useEffect, useState } from 'react';

export const DESKTOP_QUERY = '(min-width: 900px)';

/** Live `matchMedia` match; `fallback` where `matchMedia` is unavailable. */
export function useMediaQuery(query: string, fallback = true): boolean {
  const read = () => (typeof window !== 'undefined' && window.matchMedia ? window.matchMedia(query).matches : fallback);
  const [match, setMatch] = useState(read);
  useEffect(() => {
    if (typeof window === 'undefined' || !window.matchMedia) return;
    const media = window.matchMedia(query);
    const onChange = () => setMatch(media.matches);
    onChange();
    media.addEventListener('change', onChange);
    return () => media.removeEventListener('change', onChange);
  }, [query]);
  return match;
}
