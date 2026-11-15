import { clsx } from 'clsx';
import antigravityIconSvg from '../../assets/google-antigravity-icon.svg';

export function AntigravityIcon({ className }: { className?: string }) {
  return (
    <img
      src={antigravityIconSvg}
      className={clsx('object-contain shrink-0', className ?? 'h-4 w-4')}
      alt="Antigravity"
      aria-label="Antigravity"
      draggable={false}
    />
  );
}
