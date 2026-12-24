/** Size, credit and hide, shown while the character is hovered or focused. */
import { clsx } from 'clsx';
import { EyeOff, Info } from 'lucide-react';
import { useState } from 'react';
import type { Character3d } from './catalog';
import type { CharacterSize } from './placement';

const SIZES: ReadonlyArray<[CharacterSize, string, string]> = [
  ['small', 'S', 'Small'],
  ['medium', 'M', 'Medium'],
  ['large', 'L', 'Large'],
];

const BUTTON =
  'flex h-6 min-w-6 items-center justify-center rounded-md px-1 text-[11px] font-semibold text-muted transition-colors hover:bg-fg/10 hover:text-fg focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent';

export function CharacterControls({
  character,
  size,
  onSize,
  onHide,
}: {
  character: Character3d;
  size: CharacterSize;
  onSize: (size: CharacterSize) => void;
  onHide: () => void;
}) {
  const [info, setInfo] = useState(false);
  return (
    <div className="flex flex-col items-center gap-1">
      {info ? (
        <div className="w-44 rounded-lg border border-border bg-[rgb(var(--panel))] px-2.5 py-2 text-[11px] leading-snug text-muted shadow-floating">
          <div className="text-[12px] font-semibold text-fg">{character.name}</div>
          <div>
            by{' '}
            <a className="underline hover:text-fg" href={character.authorUrl} target="_blank" rel="noreferrer">
              {character.authorName}
            </a>
          </div>
          <a className="underline hover:text-fg" href={character.sourceUrl} target="_blank" rel="noreferrer">
            Model page
          </a>
        </div>
      ) : null}
      <div
        role="toolbar"
        aria-label={`${character.name} options`}
        className="flex items-center gap-0.5 rounded-lg border border-border bg-[rgb(var(--panel))] p-0.5 shadow-floating"
      >
        {SIZES.map(([value, short, label]) => (
          <button
            key={value}
            type="button"
            aria-label={`${label} size`}
            aria-pressed={size === value}
            title={`${label} size`}
            onClick={() => onSize(value)}
            className={clsx(BUTTON, size === value && 'bg-fg/10 text-fg')}
          >
            {short}
          </button>
        ))}
        <button
          type="button"
          aria-label={`About ${character.name}`}
          aria-expanded={info}
          title={`${character.name} by ${character.authorName}`}
          onClick={() => setInfo((open) => !open)}
          className={BUTTON}
        >
          <Info className="h-3.5 w-3.5" aria-hidden />
        </button>
        <button
          type="button"
          aria-label={`Hide ${character.name}`}
          title={`Hide ${character.name}`}
          onClick={onHide}
          className={BUTTON}
        >
          <EyeOff className="h-3.5 w-3.5" aria-hidden />
        </button>
      </div>
    </div>
  );
}
