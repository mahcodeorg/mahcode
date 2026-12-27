// The models side of the picker for a tool that is installed but signed out.

import { clsx } from 'clsx';
import { Check, Copy, Plug, RefreshCw } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import type { EngineConnectView } from '../../api/engines';
import type { CliEngineId } from '../../api/onboarding';
import { copyText } from '../../lib/clipboard';
import { providerLabel } from '../../lib/modelProviders';
import { Spinner } from '../ui/primitives';
import { ConnectProgress } from './ConnectSteps';
import { pressProps } from './ModelPickerPanels';

const LOGIN_COMMANDS: Record<CliEngineId, string> = {
  'claude-code': 'claude auth login',
  codex: 'codex login',
  antigravity: 'agy login',
};

const BUTTON =
  'flex min-h-[44px] shrink-0 items-center justify-center gap-1.5 rounded-lg border border-border/60 px-3 text-xs font-medium text-fg hover:bg-fg/[0.07] focus:outline-none focus-visible:ring-2 focus-visible:ring-accent disabled:opacity-50 sm:min-h-[34px]';

const PRIMARY_BUTTON =
  'flex min-h-[44px] shrink-0 items-center justify-center gap-1.5 rounded-lg bg-accent px-3.5 text-xs font-medium text-white hover:opacity-90 focus:outline-none focus-visible:ring-2 focus-visible:ring-accent disabled:opacity-50 sm:min-h-[34px]';

const CONNECT_POLL_MS = 1500;

export interface SignIn {
  engine: CliEngineId;
  loginCommand?: string;
}

export function SignInPanel({
  engine,
  loginCommand,
  onCheck,
  onConnect,
  onConnectStatus,
  onConnectCode,
}: SignIn & {
  /** Resolves to true when the tool is still signed out. */
  onCheck: () => Promise<boolean>;
  /** Starts one-click install + sign-in on the daemon host. */
  onConnect?: () => Promise<EngineConnectView>;
  /** Polls current one-click connect job status. */
  onConnectStatus?: () => Promise<EngineConnectView>;
  /** Sends a pasted sign-in code to the job. */
  onConnectCode?: (code: string) => Promise<EngineConnectView>;
}) {
  const [copied, setCopied] = useState(false);
  const [state, setState] = useState<'idle' | 'checking' | 'signed_out' | 'failed'>('idle');
  const [connectJob, setConnectJob] = useState<EngineConnectView | null>(null);
  const [connectError, setConnectError] = useState<string | null>(null);
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const pollTimer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const alive = useRef(true);
  useEffect(() => {
    alive.current = true;
    return () => {
      alive.current = false;
      clearTimeout(timer.current);
      clearTimeout(pollTimer.current);
    };
  }, []);

  const name = providerLabel(engine);
  const command = loginCommand ?? LOGIN_COMMANDS[engine];
  const connecting = connectJob?.phase === 'installing' || connectJob?.phase === 'signing_in';

  const pollConnect = () => {
    if (!onConnectStatus) return;
    clearTimeout(pollTimer.current);
    pollTimer.current = setTimeout(async () => {
      if (!alive.current) return;
      try {
        const view = await onConnectStatus();
        if (!alive.current) return;
        setConnectJob(view);
        if (view.phase === 'installing' || view.phase === 'signing_in') {
          pollConnect();
        } else if (view.phase === 'connected') {
          setConnectError(null);
          // With something to read, the person asks for the models with Check again.
          if (!view.message) await onCheck().catch(() => true);
        } else if (view.phase === 'failed') {
          setConnectError(view.message ?? `Could not connect ${name}.`);
        }
      } catch {
        if (alive.current) setConnectError(`Lost connection while signing in to ${name}.`);
      }
    }, CONNECT_POLL_MS);
  };

  const connect = () => {
    if (!onConnect || connecting) return;
    setConnectError(null);
    setState('idle');
    setConnectJob({ engine, phase: 'signing_in', message: `Opening ${name} sign-in…` });
    onConnect().then(
      (view) => {
        if (!alive.current) return;
        setConnectJob(view);
        if (view.phase === 'connected') {
          if (!view.message) void onCheck().catch(() => true);
        } else if (view.phase === 'failed') {
          setConnectError(view.message ?? `Could not connect ${name}.`);
        } else if (view.phase === 'installing' || view.phase === 'signing_in') {
          pollConnect();
        }
      },
      (err: unknown) => {
        if (!alive.current) return;
        setConnectJob(null);
        setConnectError(err instanceof Error ? err.message : `Could not start ${name} sign-in.`);
      },
    );
  };

  const copy = () => {
    void copyText(command).then((ok) => {
      if (!ok) return;
      setCopied(true);
      clearTimeout(timer.current);
      timer.current = setTimeout(() => setCopied(false), 1500);
    });
  };
  const check = () => {
    if (state === 'checking') return;
    setState('checking');
    onCheck().then(
      (still) => setState(still ? 'signed_out' : 'idle'),
      () => setState('failed'),
    );
  };

  return (
    <div data-sign-in className="scroll-thin min-h-0 flex-1 space-y-3 overflow-y-auto overscroll-contain px-3.5 pb-3.5 pt-1.5 text-[13px]">
      <p className="text-fg">{name} is installed but not signed in.</p>
      {onConnect && (
        <div className="space-y-1.5">
          <div className="flex flex-wrap items-center gap-2">
            <button type="button" {...pressProps(connect)} disabled={connecting} className={PRIMARY_BUTTON}>
              {connecting ? <Spinner className="h-3.5 w-3.5 motion-reduce:animate-none" /> : <Plug className="h-3.5 w-3.5" aria-hidden />}
              {connecting ? 'Connecting…' : 'Connect'}
            </button>
            <button type="button" {...pressProps(check)} disabled={state === 'checking'} className={BUTTON}>
              {state === 'checking' ? <Spinner className="h-3.5 w-3.5 motion-reduce:animate-none" /> : <RefreshCw className="h-3.5 w-3.5" aria-hidden />}
              Check again
            </button>
          </div>
          {connecting && connectJob && <ConnectProgress job={connectJob} onCode={onConnectCode} />}
          {connectJob?.phase === 'connected' && connectJob.message && (
            <p role="status" className="text-xs text-warn">
              {connectJob.message}
            </p>
          )}
          {connectError && (
            <p role="alert" className="text-xs text-danger">
              {connectError}
            </p>
          )}
        </div>
      )}
      <p className="text-xs text-muted">
        Or run this {command.startsWith('& ') ? 'in PowerShell' : 'in a terminal'} on the computer running mahcode, then check again.
      </p>
      <div className="flex items-stretch gap-2">
        <code className="flex min-w-0 flex-1 select-all items-center break-all rounded-lg border border-border/60 bg-fg/[0.04] px-2.5 py-1.5 font-mono text-xs text-fg">
          {command}
        </code>
        <button type="button" {...pressProps(copy)} aria-label="Copy command" className={clsx(BUTTON, copied && 'text-success')}>
          {copied ? <Check className="h-3.5 w-3.5" aria-hidden /> : <Copy className="h-3.5 w-3.5" aria-hidden />}
          {copied ? 'Copied' : 'Copy'}
        </button>
      </div>
      {engine === 'claude-code' && (
        <p className="text-xs text-muted">
          Signing in to the Claude desktop app doesn’t sign in Claude Code. Connect sets up a 1-year Claude Code token automatically.
        </p>
      )}
      <div className="flex flex-wrap items-center gap-x-3 gap-y-2">
        {!onConnect && (
          <button type="button" {...pressProps(check)} disabled={state === 'checking'} className={BUTTON}>
            {state === 'checking' ? <Spinner className="h-3.5 w-3.5 motion-reduce:animate-none" /> : <RefreshCw className="h-3.5 w-3.5" aria-hidden />}
            Check again
          </button>
        )}
        <span role="status" className="text-xs text-muted">
          {state === 'signed_out' ? 'Still not signed in.' : state === 'failed' ? 'Couldn’t check. Try again.' : ''}
        </span>
      </div>
    </div>
  );
}
