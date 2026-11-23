import { clsx } from 'clsx';
import antigravityIconPng from '../../assets/google-antigravity-icon.png';

export function AntigravityIcon({ className }: { className?: string }) {
  return (
    <img
      src={antigravityIconPng}
      className={clsx('object-contain shrink-0', className ?? 'h-4 w-4')}
      alt="Antigravity"
      aria-label="Antigravity"
      draggable={false}
    />
  );
}
