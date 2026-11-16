import { clsx } from 'clsx';

/**
 * Animated mahcode geometric emblem: a subtle ambient glow behind a crisp
 * squircle badge containing the signature M-stroke and terminal spark.
 */
export function MahcodeLogo({
  size = 56,
  animated = true,
  className,
}: {
  size?: number;
  animated?: boolean;
  className?: string;
}) {
  return (
    <div
      className={clsx('relative inline-flex items-center justify-center select-none', className)}
      style={{ width: size, height: size }}
      aria-hidden="true"
    >
      <div
        className={clsx(
          'pointer-events-none absolute -inset-3 rounded-full bg-accent/20 blur-xl',
          animated && 'mahcode-logo-glow',
        )}
      />
      <svg
        viewBox="0 0 64 64"
        width={size}
        height={size}
        className={clsx('relative drop-shadow-sm', animated && 'mahcode-logo-float')}
        fill="none"
        xmlns="http://www.w3.org/2000/svg"
      >
        <defs>
          <linearGradient id="mahcode-badge-bg" x1="8" y1="6" x2="56" y2="58" gradientUnits="userSpaceOnUse">
            <stop offset="0%" stopColor="rgb(var(--raised))" />
            <stop offset="100%" stopColor="rgb(var(--surface))" />
          </linearGradient>
          <linearGradient id="mahcode-stroke" x1="16" y1="18" x2="48" y2="46" gradientUnits="userSpaceOnUse">
            <stop offset="0%" stopColor="rgb(var(--fg))" />
            <stop offset="55%" stopColor="rgb(var(--fg))" />
            <stop offset="100%" stopColor="rgb(var(--accent))" />
          </linearGradient>
        </defs>

        <rect
          x="3"
          y="3"
          width="58"
          height="58"
          rx="16"
          fill="url(#mahcode-badge-bg)"
          stroke="rgb(var(--border))"
          strokeWidth="1.5"
        />

        {/* Subtle inner highlight ring */}
        <rect
          x="4.5"
          y="4.5"
          width="55"
          height="55"
          rx="14.5"
          stroke="rgb(var(--fg))"
          strokeOpacity="0.06"
          strokeWidth="1"
        />

        {/* Signature M path */}
        <path
          d="M19 43V22L32 35.5L45 22V43"
          stroke="url(#mahcode-stroke)"
          strokeWidth="4.25"
          strokeLinecap="round"
          strokeLinejoin="round"
          className={animated ? 'mahcode-logo-path' : undefined}
        />

        {/* Terminal cursor dot */}
        <circle cx="45" cy="43" r="2.2" fill="rgb(var(--accent))" className={animated ? 'pulse-dot' : undefined} />
      </svg>
    </div>
  );
}
