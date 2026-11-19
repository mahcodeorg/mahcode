import { clsx } from 'clsx';
import { Check, Copy } from 'lucide-react';
import { useEffect, useRef, useState, type MouseEvent } from 'react';
import { copyText } from '../../lib/clipboard';

/** Subtle copy-to-clipboard button with transient "Copied" feedback. */
export function CopyButton({
  text,
  label = 'Copy',
  className,
}: {
  text: string | (() => string);
  label?: string;
  className?: string;
}) {
  const [copied, setCopied] = useState(false);
  const timerRef = useRef<number | null>(null);

  useEffect(() => {
    return () => {
      if (timerRef.current !== null) window.clearTimeout(timerRef.current);
    };
  }, []);

  const onClick = (e: MouseEvent<HTMLButtonElement>) => {
    e.stopPropagation();
    const value = typeof text === 'function' ? text() : text;
    if (!value) return;
    void copyText(value).then((ok) => {
      if (!ok) return;
      setCopied(true);
      if (timerRef.current !== null) window.clearTimeout(timerRef.current);
      timerRef.current = window.setTimeout(() => setCopied(false), 1500);
    });
  };

  return (
    <button
      type="button"
      onClick={onClick}
      aria-label={copied ? 'Copied' : label}
      title={copied ? 'Copied' : label}
      className={clsx(
        'inline-flex select-none items-center gap-1 rounded px-1.5 py-0.5 text-[11px] font-medium leading-4 transition-opacity',
        copied ? 'text-success !opacity-100' : 'text-faint hover:bg-raised hover:text-fg',
        className,
      )}
    >
      {copied ? <Check className="h-3 w-3 shrink-0" aria-hidden /> : <Copy className="h-3 w-3 shrink-0" aria-hidden />}
      <span>{copied ? 'Copied' : 'Copy'}</span>
    </button>
  );
}
