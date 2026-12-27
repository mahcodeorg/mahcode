// What a running Connect asks of the person: open the provider's sign-in page,
// type a one-time code there, or paste the page's code back.

import { Check, Copy, ExternalLink } from 'lucide-react';
import { useEffect, useRef, useState, type KeyboardEvent } from 'react';
import type { ConnectSignIn, EngineConnectView } from '../../api/engines';
import { copyText } from '../../lib/clipboard';

const BUTTON =
  'flex min-h-[44px] shrink-0 items-center justify-center gap-1.5 rounded-lg border border-border/60 px-3 text-xs font-medium text-fg hover:bg-fg/[0.07] focus:outline-none focus-visible:ring-2 focus-visible:ring-accent disabled:opacity-50 sm:min-h-[34px]';

function CopyButton({ text, label }: { text: string; label: string }) {
  const [copied, setCopied] = useState(false);
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  useEffect(() => () => clearTimeout(timer.current), []);
  const copy = () =>
    void copyText(text).then((ok) => {
      if (!ok) return;
      setCopied(true);
      clearTimeout(timer.current);
      timer.current = setTimeout(() => setCopied(false), 1500);
    });
  return (
    <button type="button" onClick={copy} aria-label={label} className={BUTTON}>
      {copied ? <Check className="h-3.5 w-3.5 text-success" aria-hidden /> : <Copy className="h-3.5 w-3.5" aria-hidden />}
      {copied ? 'Copied' : label}
    </button>
  );
}

function PasteCode({ onSubmit }: { onSubmit: (code: string) => Promise<unknown> }) {
  const [code, setCode] = useState('');
  const [sending, setSending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const send = () => {
    const value = code.trim();
    if (!value || sending) return;
    setSending(true);
    setError(null);
    onSubmit(value).then(
      () => setCode(''),
      (e: unknown) => {
        setSending(false);
        setError(e instanceof Error ? e.message.replace(/^\d+ (bad request: )?/, '') : 'Could not send the code.');
      },
    );
  };
  // Enter sends the code, and never submits a surrounding form.
  const onKeyDown = (e: KeyboardEvent) => {
    e.stopPropagation();
    if (e.key === 'Enter') {
      e.preventDefault();
      send();
    }
  };
  return (
    <div className="space-y-1">
      <p>After signing in, paste the code the page shows:</p>
      <div className="flex items-stretch gap-2">
        <input
          type="text"
          value={code}
          onChange={(e) => setCode(e.target.value)}
          onKeyDown={onKeyDown}
          aria-label="Sign-in code"
          autoComplete="off"
          autoCapitalize="off"
          spellCheck={false}
          className="min-h-[44px] w-0 min-w-0 flex-1 rounded-lg border border-border/60 bg-bg px-2.5 font-mono text-base text-fg focus:outline-none focus-visible:ring-2 focus-visible:ring-accent sm:min-h-[34px] sm:text-xs"
        />
        <button type="button" onClick={send} disabled={!code.trim() || sending} className={BUTTON}>
          {sending ? 'Sending…' : 'Send code'}
        </button>
      </div>
      {error && (
        <p role="alert" className="text-danger">
          {error}
        </p>
      )}
    </div>
  );
}

function Steps({ signIn, onCode }: { signIn: ConnectSignIn; onCode?: (code: string) => Promise<unknown> }) {
  return (
    <div className="space-y-2 rounded-lg border border-border/60 bg-fg/[0.04] p-2.5 text-xs text-muted">
      <div className="flex flex-wrap items-center gap-2">
        <a href={signIn.url} target="_blank" rel="noopener noreferrer" className={BUTTON}>
          <ExternalLink className="h-3.5 w-3.5" aria-hidden /> Open sign-in page
        </a>
        <CopyButton text={signIn.url} label="Copy link" />
      </div>
      {signIn.user_code && (
        <div className="flex flex-wrap items-center gap-2">
          <span>Enter this one-time code there:</span>
          <code className="select-all rounded bg-raised px-2 py-1 font-mono text-sm text-fg">{signIn.user_code}</code>
          <CopyButton text={signIn.user_code} label="Copy code" />
        </div>
      )}
      {signIn.this_computer_only && <p>This link only works in a browser on the computer running mahcode.</p>}
      {signIn.accepts_code && onCode && <PasteCode key={signIn.url} onSubmit={onCode} />}
    </div>
  );
}

/** The progress line of a running job, with its sign-in steps when there are any. */
export function ConnectProgress({ job, onCode }: { job: EngineConnectView; onCode?: (code: string) => Promise<unknown> }) {
  return (
    <div className="w-full space-y-1.5">
      {job.message && (
        <p role="status" className="text-xs text-muted">
          {job.message}
        </p>
      )}
      {job.sign_in?.url.startsWith('https://') && <Steps signIn={job.sign_in} onCode={onCode} />}
    </div>
  );
}
