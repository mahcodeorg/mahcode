// Full-width listening panel shown in place of the composer while dictating.
// Dictation keeps going through pauses; only Stop (keep the text) or Cancel
// (drop it) ends it.

import clsx from 'clsx';
import { Mic, Square } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';

export function formatClock(ms: number): string {
  const total = Math.max(0, Math.floor(ms / 1000));
  const m = Math.floor(total / 60);
  return `${m}:${(total % 60).toString().padStart(2, '0')}`;
}

export function DictationOverlay({
  transcript,
  hearing,
  startedAt,
  onStop,
  onCancel,
}: {
  transcript: string;
  hearing: boolean;
  startedAt: number | null;
  onStop: () => void;
  onCancel: () => void;
}) {
  const [now, setNow] = useState(() => Date.now());
  const textRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const id = setInterval(() => setNow(Date.now()), 500);
    return () => clearInterval(id);
  }, []);

  useEffect(() => {
    const el = textRef.current;
    if (el) el.scrollTop = el.scrollHeight;
  }, [transcript]);

  return (
    <div
      role="dialog"
      aria-label="Dictation"
      data-testid="dictation-overlay"
      className="mx-auto mb-3 flex w-full max-w-[46rem] flex-col rounded-2xl border border-danger/30 bg-chat-composer-surface p-4 shadow-lg"
    >
      <div className="flex items-center gap-2 text-[13px]">
        <span className={clsx('h-2 w-2 rounded-full bg-danger', hearing && 'animate-pulse')} aria-hidden />
        <span className="font-medium text-fg" aria-live="polite">
          {hearing ? 'Listening' : 'Listening — take your time'}
        </span>
        <span className="ml-auto tabular-nums text-muted" data-testid="dictation-clock">
          {formatClock(startedAt ? now - startedAt : 0)}
        </span>
      </div>

      <div className="flex justify-center py-5">
        <div className="relative flex h-20 w-20 items-center justify-center">
          {hearing && <span className="absolute inset-0 animate-ping rounded-full bg-danger/25" aria-hidden />}
          <span
            className={clsx(
              'absolute inset-0 rounded-full transition-transform duration-300',
              hearing ? 'scale-110 bg-danger/20' : 'scale-100 bg-danger/10',
            )}
            aria-hidden
          />
          <Mic className="relative h-8 w-8 text-danger" />
        </div>
      </div>

      <div
        ref={textRef}
        className="scroll-thin max-h-[30vh] min-h-[4.5rem] overflow-y-auto whitespace-pre-wrap break-words px-1 text-[17px] leading-7"
      >
        {transcript ? <span className="text-fg">{transcript}</span> : <span className="text-faint">Start speaking…</span>}
      </div>

      <div className="mt-4 flex items-center gap-3">
        <button
          type="button"
          onClick={onCancel}
          className="h-11 rounded-full px-4 text-[14px] text-muted transition-colors hover:bg-raised hover:text-fg"
        >
          Cancel
        </button>
        <button
          type="button"
          onClick={onStop}
          aria-label="Stop dictation"
          className="ml-auto flex h-12 items-center gap-2 rounded-full bg-danger px-6 text-[15px] font-medium text-white shadow-sm transition-opacity hover:opacity-90"
        >
          <Square className="h-4 w-4 fill-current" />
          Stop
        </button>
      </div>
    </div>
  );
}
