export function AntigravityIcon({ className = 'h-4 w-4' }: { className?: string }) {
  return (
    <svg
      viewBox="0 0 24 24"
      fill="none"
      xmlns="http://www.w3.org/2000/svg"
      className={className}
      aria-label="Antigravity"
    >
      <defs>
        <linearGradient id="agy-grad" x1="0%" y1="100%" x2="100%" y2="0%">
          <stop offset="0%" stopColor="#2979FF" />
          <stop offset="30%" stopColor="#00E5FF" />
          <stop offset="60%" stopColor="#76FF03" />
          <stop offset="85%" stopColor="#FFD600" />
          <stop offset="100%" stopColor="#FF3D00" />
        </linearGradient>
      </defs>
      <path
        d="M5 20C6.5 14 8.5 5 12 5C15.5 5 17.5 14 19 20"
        stroke="url(#agy-grad)"
        strokeWidth="3.2"
        strokeLinecap="round"
        strokeLinejoin="round"
      />
    </svg>
  );
}
