import { clsx } from 'clsx';
import claudeCodeIconSvg from '../../assets/claude-code-icon.svg';

export function ClaudeCodeIcon({ className }: { className?: string }) {
  return (
    <img
      src={claudeCodeIconSvg}
      className={clsx('object-contain shrink-0', className ?? 'h-4 w-4')}
      alt="Claude Code"
      aria-label="Claude Code"
      draggable={false}
    />
  );
}
