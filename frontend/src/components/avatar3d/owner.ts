/** Only one live character at a time: the newest chat that asks gets it. */
import { useEffect, useState } from 'react';

const claims: symbol[] = [];
const listeners = new Set<() => void>();
const changed = () => listeners.forEach((listener) => listener());

export function useSoleCharacter(wanted: boolean): boolean {
  const [owns, setOwns] = useState(false);
  useEffect(() => {
    if (!wanted) return;
    // A symbol: the compiler would share an empty function between chats.
    const claim = Symbol('3d-character');
    const update = () => setOwns(claims[claims.length - 1] === claim);
    claims.push(claim);
    listeners.add(update);
    changed();
    return () => {
      listeners.delete(update);
      claims.splice(claims.indexOf(claim), 1);
      setOwns(false);
      changed();
    };
  }, [wanted]);
  return wanted && owns;
}
