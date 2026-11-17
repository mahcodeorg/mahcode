import { clsx } from 'clsx';

export function OpenCodeIcon({ className }: { className?: string }) {
  return (
    <svg
      xmlns="http://www.w3.org/2000/svg"
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.5"
      strokeLinecap="round"
      strokeLinejoin="round"
      className={clsx('object-contain shrink-0', className ?? 'h-4 w-4')}
      aria-label="OpenCode"
    >
      <path d="M2 12s4-8 10-8 10 8 10 8" />
      <circle cx="6" cy="12" r="2" />
      <circle cx="18" cy="12" r="2" />
    </svg>
  );
}
