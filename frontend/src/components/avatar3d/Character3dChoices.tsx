/** The "3D characters" group of the avatar picker: picture, name and author. */
import { clsx } from 'clsx';
import { CHARACTERS_3D } from './catalog';

export function Character3dChoices({
  value,
  onChange,
  showFooterLabel = true,
  className,
}: {
  value: string;
  onChange: (icon: string) => void;
  showFooterLabel?: boolean;
  className?: string;
}) {
  if (CHARACTERS_3D.length === 0) return null;
  return (
    <div className={clsx('space-y-1.5', showFooterLabel && 'pb-1.5', className)}>
      <span className="block text-[11px] font-medium text-muted">3D characters</span>
      <div
        role="radiogroup"
        aria-label="3D character"
        className="scroll-thin grid max-h-64 grid-cols-[repeat(auto-fill,minmax(104px,1fr))] gap-2 overflow-y-auto rounded-lg border border-border/60 bg-surface/60 p-2"
      >
        {CHARACTERS_3D.map((character) => {
          const selected = value === character.icon;
          return (
            <div key={character.id} className="min-w-0 text-center">
              <button
                type="button"
                role="radio"
                aria-checked={selected}
                aria-label={`${character.name}, 3D character by ${character.authorName}`}
                onClick={() => onChange(character.icon)}
                className={clsx(
                  'block w-full overflow-hidden rounded-xl transition-all focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[rgb(var(--accent))]',
                  selected
                    ? 'ring-2 ring-[rgb(var(--accent))] ring-offset-1 ring-offset-[rgb(var(--panel))]'
                    : 'opacity-90 hover:opacity-100 hover:brightness-110',
                )}
              >
                {/* The first frame of the mood strip. */}
                <span
                  aria-hidden
                  className="block aspect-square w-full"
                  style={{ backgroundImage: `url(${character.portrait})`, backgroundSize: '600% 100%' }}
                />
              </button>
              <span className="mt-1 block truncate text-[12px] font-medium text-fg">{character.name}</span>
              <a
                href={character.sourceUrl}
                target="_blank"
                rel="noreferrer"
                title={`${character.name} by ${character.authorName}: model page`}
                className="block truncate text-[10px] text-faint hover:text-fg hover:underline"
              >
                by {character.authorName}
              </a>
            </div>
          );
        })}
      </div>
      {showFooterLabel ? <span className="block text-[11px] font-medium text-muted">2D avatars</span> : null}
    </div>
  );
}
