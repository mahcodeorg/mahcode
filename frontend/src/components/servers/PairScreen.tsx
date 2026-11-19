import { CheckCircle2, Link2, ShieldCheck, XCircle } from 'lucide-react';
import { useEffect, useRef, useState, type ReactNode } from 'react';
import { formatSas } from '../../relay/noise';
import {
  PairingFailure,
  PairingLinkError,
  parsePairingLink,
  startPairing,
  type PairingHandle,
  type PairingLink,
  type PairingResult,
} from '../../relay/pairing';
import { currentPlatform } from '../../lib/platform';
import { Button, Field, Spinner, inputClass } from '../ui/primitives';
import { Sheet } from '../ui/Sheet';
import { QrScanButton } from './QrScanButton';

type Step =
  | { kind: 'enter' }
  | { kind: 'confirm'; link: PairingLink }
  | { kind: 'connecting'; link: PairingLink }
  | { kind: 'approve'; link: PairingLink; sas: string; fingerprint: string }
  | { kind: 'success'; name: string }
  | { kind: 'failed'; message: string };

const DEVICE_NAMES = { android: 'Android phone', ios: 'iPhone', macos: 'Mac', web: 'Web browser' } as const;

function defaultDeviceName(): string {
  return DEVICE_NAMES[currentPlatform()];
}

function hostOf(url: string): string {
  try {
    return new URL(url).host;
  } catch {
    return url;
  }
}

function countdown(expiresAt: number, now: number): string {
  const seconds = Math.max(0, Math.ceil((expiresAt - now) / 1000));
  return `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, '0')}`;
}

/**
 * Pair this device with a daemon through the relay (design §7, §8.4). A link
 * from a deep link or QR code only pre-fills the confirm step: nothing
 * connects until the user taps "Pair".
 */
export function PairScreen({
  initialLink,
  onPaired,
  onClose,
}: {
  initialLink?: string;
  /** Stores the result and adds/selects "<name> (via relay)". */
  onPaired: (result: PairingResult) => Promise<void> | void;
  onClose: () => void;
}) {
  const [text, setText] = useState(initialLink ?? '');
  const [step, setStep] = useState<Step>({ kind: 'enter' });
  const [error, setError] = useState<string | null>(null);
  const [deviceName, setDeviceName] = useState(defaultDeviceName);
  const [now, setNow] = useState(() => Date.now());
  const handle = useRef<PairingHandle | null>(null);

  const review = (value: string) => {
    setText(value);
    try {
      setStep({ kind: 'confirm', link: parsePairingLink(value) });
      setError(null);
    } catch (problem) {
      setError(problem instanceof PairingLinkError ? problem.message : 'Not a valid pairing link.');
      setStep({ kind: 'enter' });
    }
  };

  // A deep link or scan pre-fills the link; parse it once on open.
  useEffect(() => {
    if (initialLink) review(initialLink);
    return () => handle.current?.cancel();
  }, [initialLink]);

  const ticking = step.kind === 'confirm' || step.kind === 'connecting' || step.kind === 'approve';
  useEffect(() => {
    if (!ticking) return;
    const timer = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, [ticking]);

  const pair = (link: PairingLink) => {
    if (link.expiresAt <= Date.now()) {
      setStep({ kind: 'failed', message: 'This pairing link has expired. Start a new pairing on your computer.' });
      return;
    }
    setStep({ kind: 'connecting', link });
    const current = startPairing(
      link,
      { deviceName, platform: currentPlatform() },
      { onWaitingApproval: ({ sas, fingerprint }) => setStep({ kind: 'approve', link, sas, fingerprint }) },
    );
    handle.current = current;
    current.result.then(
      async (result) => {
        if (handle.current !== current) return;
        handle.current = null;
        await onPaired(result);
        setStep({ kind: 'success', name: result.machineName });
      },
      (failure: unknown) => {
        if (handle.current !== current) return;
        handle.current = null;
        setStep({ kind: 'failed', message: failure instanceof PairingFailure ? failure.message : 'Pairing failed.' });
      },
    );
  };

  const close = () => {
    handle.current?.cancel();
    handle.current = null;
    onClose();
  };

  const restart = () => {
    setText('');
    setError(null);
    setStep({ kind: 'enter' });
  };

  let footer: ReactNode = null;
  if (step.kind === 'enter') {
    footer = (
      <div className="flex justify-end gap-2">
        <Button variant="ghost" onClick={close}>
          Cancel
        </Button>
        <Button variant="primary" onClick={() => review(text)} disabled={!text.trim()}>
          Continue
        </Button>
      </div>
    );
  } else if (step.kind === 'confirm') {
    footer = (
      <div className="flex justify-end gap-2">
        <Button variant="ghost" onClick={restart}>
          Back
        </Button>
        <Button variant="primary" onClick={() => pair(step.link)} disabled={!deviceName.trim()}>
          <ShieldCheck className="h-4 w-4" /> Pair
        </Button>
      </div>
    );
  } else if (step.kind === 'failed') {
    footer = (
      <div className="flex justify-end gap-2">
        <Button variant="ghost" onClick={close}>
          Close
        </Button>
        <Button variant="primary" onClick={restart}>
          Use another link
        </Button>
      </div>
    );
  } else {
    footer = (
      <div className="flex justify-end">
        <Button variant={step.kind === 'success' ? 'primary' : 'ghost'} onClick={close}>
          {step.kind === 'success' ? 'Done' : 'Cancel'}
        </Button>
      </div>
    );
  }

  return (
    <Sheet title="Pair with a computer" onClose={close} footer={footer}>
      {step.kind === 'enter' && (
        <div className="space-y-4">
          <p className="text-sm text-muted">
            Run <code className="rounded bg-raised px-1 font-mono text-xs">mc relay pair</code> on the computer, then scan its QR
            code or paste the pairing link.
          </p>
          <QrScanButton onScan={review} onError={setError} />
          <Field label="Pairing link">
            <textarea
              className={`${inputClass} min-h-[96px] py-2 font-mono text-xs`}
              value={text}
              onChange={(e) => setText(e.target.value)}
              placeholder="mahcode://pair?v=1&relay=…"
              autoCapitalize="off"
              autoCorrect="off"
              spellCheck={false}
              autoFocus={currentPlatform() !== 'android' && currentPlatform() !== 'ios'}
            />
          </Field>
          {error && <p className="text-sm text-danger">{error}</p>}
        </div>
      )}

      {step.kind === 'confirm' && (
        <div className="space-y-4">
          <div className="rounded-xl border border-border bg-raised/50 px-4 py-3">
            <p className="flex items-center gap-2 font-medium">
              <Link2 className="h-4 w-4 text-muted" /> {step.link.name}
            </p>
            <p className="mt-1 font-mono text-xs text-muted">via {hostOf(step.link.relayUrl)}</p>
            <p className="mt-1 text-xs text-muted">Link expires in {countdown(step.link.expiresAt, now)}</p>
          </div>
          <Field label="Name for this device" hint="Shown on the computer when you approve, and in its device list.">
            <input className={inputClass} value={deviceName} maxLength={64} onChange={(e) => setDeviceName(e.target.value)} />
          </Field>
          <p className="text-xs text-muted">Only continue if you started this pairing yourself on that computer.</p>
        </div>
      )}

      {step.kind === 'connecting' && (
        <div className="flex flex-col items-center gap-3 py-8 text-sm text-muted">
          <Spinner className="h-6 w-6" />
          Connecting securely to {step.link.name}…
        </div>
      )}

      {step.kind === 'approve' && (
        <div className="space-y-5 py-2 text-center">
          <p className="text-sm text-muted">Enter this code on your computer to approve {step.link.name}:</p>
          <p className="font-mono text-4xl font-semibold tracking-widest" aria-live="polite">
            {formatSas(step.sas)}
          </p>
          <div className="rounded-xl border border-border bg-raised/50 px-4 py-3 text-left text-xs">
            <p className="text-muted">This device's fingerprint</p>
            <p className="mt-0.5 font-mono text-sm text-fg">{step.fingerprint}</p>
            <p className="mt-2 text-muted">The computer shows the same fingerprint. Expires in {countdown(step.link.expiresAt, now)}.</p>
          </div>
          <p className="flex items-center justify-center gap-2 text-xs text-muted">
            <Spinner /> Waiting for approval…
          </p>
        </div>
      )}

      {step.kind === 'success' && (
        <div className="flex flex-col items-center gap-3 py-8 text-center">
          <CheckCircle2 className="h-8 w-8 text-success" />
          <p className="font-medium">Paired with {step.name}</p>
          <p className="text-sm text-muted">Added as “{step.name} (via relay)”.</p>
        </div>
      )}

      {step.kind === 'failed' && (
        <div className="flex flex-col items-center gap-3 py-8 text-center">
          <XCircle className="h-8 w-8 text-danger" />
          <p className="text-sm text-fg">{step.message}</p>
        </div>
      )}
    </Sheet>
  );
}
