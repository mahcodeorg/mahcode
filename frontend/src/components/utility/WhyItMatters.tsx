import { useId } from 'react';
import { WHY_CLOSE, WHY_POINTS } from './utilityText';

/** Why the choice of utility model is worth a moment. */
export function WhyItMatters({ compact = false }: { compact?: boolean }) {
  const heading = useId();
  return (
    <section
      aria-labelledby={heading}
      className={`rounded-xl border-l-2 border-accent bg-accent/[0.06] px-3 leading-snug ${
        compact ? 'py-2 text-xs' : 'py-2.5 text-[13px]'
      }`}
    >
      <h2 id={heading} className="font-semibold text-fg">
        Why it matters
      </h2>
      <ul className="mt-1 list-disc space-y-0.5 pl-4 text-muted">
        {WHY_POINTS.map(({ lead, rest }) => (
          <li key={lead}>
            <span className="font-medium text-fg">{lead}:</span> {rest}
          </li>
        ))}
      </ul>
      <p className="mt-1 text-muted">{WHY_CLOSE}</p>
    </section>
  );
}
