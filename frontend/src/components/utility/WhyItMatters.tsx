import { ArrowRightLeft, Brain, MessagesSquare } from 'lucide-react';
import { useId } from 'react';
import { WHY_CLOSE, WHY_POINTS } from './utilityText';

const ICONS = [MessagesSquare, Brain, ArrowRightLeft];

/** Why the choice of utility model is worth a moment. */
export function WhyItMatters() {
  const heading = useId();
  return (
    <section aria-labelledby={heading} className="rounded-xl border border-accent/25 bg-accent/[0.06] p-3 text-xs leading-snug">
      <h2 id={heading} className="text-[13px] font-semibold text-fg">
        Why it matters
      </h2>
      <ul className="mt-2 grid gap-1.5 sm:grid-cols-3 sm:gap-3">
        {WHY_POINTS.map(({ lead, rest }, i) => {
          const Icon = ICONS[i]!;
          return (
            <li key={lead} className="flex items-start gap-2 text-muted">
              <Icon aria-hidden="true" className="mt-px h-4 w-4 shrink-0 text-accent" />
              <span className="min-w-0">
                <span className="font-medium text-fg sm:block">{lead}. </span>
                {rest}
              </span>
            </li>
          );
        })}
      </ul>
      <p className="mt-2 border-t border-accent/15 pt-2 text-muted">{WHY_CLOSE}</p>
    </section>
  );
}
