import { clsx } from 'clsx';

/**
 * Animated mahcode geometric emblem: a subtle ambient glow behind a crisp
 * squircle badge containing the Kinetic Prompt chevron and glowing cursor block.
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
          <linearGradient id="mahcode-chevron" x1="18.3" y1="32" x2="33.8" y2="32" gradientUnits="userSpaceOnUse">
            <stop offset="0%" stopColor="#22d3ee" />
            <stop offset="55%" stopColor="#38bdf8" />
            <stop offset="100%" stopColor="#fb923c" />
          </linearGradient>
          <linearGradient id="mahcode-cursor" x1="41.75" y1="20.7" x2="41.75" y2="43.3" gradientUnits="userSpaceOnUse">
            <stop offset="0%" stopColor="#fbbf24" />
            <stop offset="100%" stopColor="#f97316" />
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

        {/* Kinetic Prompt chevron */}
        <path
          d="M21.8 20L33.8 32L21.8 44L18.3 40.5L26.8 32L18.3 23.5Z"
          fill="url(#mahcode-chevron)"
          className={animated ? 'mahcode-logo-path' : undefined}
        />

        {/* Terminal cursor block */}
        <rect
          x="37.8"
          y="20.7"
          width="7.9"
          height="22.6"
          rx="1.5"
          fill="url(#mahcode-cursor)"
          className={animated ? 'pulse-dot' : undefined}
        />
      </svg>
    </div>
  );
}
