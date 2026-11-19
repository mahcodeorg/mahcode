import { clsx } from 'clsx';
import codexIconSvg from '../../assets/codex-icon.svg';

export function CodexIcon({ className }: { className?: string }) {
  return (
    <img
      src={codexIconSvg}
      className={clsx('object-contain shrink-0', className ?? 'h-4 w-4')}
      alt="Codex"
      aria-label="Codex"
      draggable={false}
    />
  );
}
