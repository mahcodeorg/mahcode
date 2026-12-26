// What someone sees when no server is saved and none answers on this computer.

import { Check, Copy, Link2 } from 'lucide-react';
import { useState, type ReactNode } from 'react';
import { copyText } from '../../lib/clipboard';
import type { DeviceKind, Probe } from '../../lib/localDaemon';
import type { ServerDraft } from '../../store/servers';
import { MahcodeLogo } from '../ui/MahcodeLogo';
import { Button, IconButton, Spinner } from '../ui/primitives';
import { ServerForm } from './ServerForm';

export const INSTALL_COMMAND = 'curl -fsSL https://raw.githubusercontent.com/mahcodeorg/mahcode/main/scripts/install.sh | sh';
export const START_COMMAND = 'mahcode server start';
const PHONE_GUIDE = 'https://github.com/mahcodeorg/mahcode/blob/main/docs/agents/phone.md';

export function FirstRunScreen({
  probe,
  device,
  onOtherComputer,
  onPair,
  onAddWithToken,
}: {
  probe: Exclude<Probe, { kind: 'ok' }>;
  device: DeviceKind;
  onOtherComputer: () => void;
  onPair: () => void;
  onAddWithToken: (draft: ServerDraft) => void;
}) {
  const [entering, setEntering] = useState(false);
  const other = (
    <Button variant="ghost" onClick={onOtherComputer}>
      Connect to another computer
    </Button>
  );

  let title: string;
  let body: ReactNode;
  if (probe.kind === 'token') {
    title = 'mahcode asks for a token';
    body = (
      <>
        <p className="text-sm text-muted">
          mahcode is running at <span className="font-mono text-xs">{probe.baseUrl}</span> and only lets in people who have
          its token. Whoever set it up can give it to you.
        </p>
        <Actions>
          <Button variant="primary" onClick={() => setEntering(true)}>
            Enter the token
          </Button>
          {other}
        </Actions>
      </>
    );
  } else if (device === 'phone') {
    title = 'mahcode runs on your computer';
    body = (
      <>
        <p className="text-sm text-muted">
          Install it on a Mac or Linux computer, then pair this phone with it. On the computer, run{' '}
          <code className="whitespace-nowrap font-mono text-xs text-fg">mahcode relay pair</code> and scan the code it shows.
        </p>
        <p className="text-sm text-muted">
          Pairing goes through a relay, which is set up once.{' '}
          <a href={PHONE_GUIDE} target="_blank" rel="noreferrer" className="text-accent underline underline-offset-2">
            How to connect a phone
          </a>
        </p>
        <Actions>
          <Button variant="primary" onClick={onPair}>
            <Link2 className="h-4 w-4" /> Pair with your computer
          </Button>
          <Button variant="ghost" onClick={onOtherComputer}>
            Enter an address instead
          </Button>
        </Actions>
      </>
    );
  } else if (probe.kind === 'refused') {
    title = 'This app can’t use what is running here';
    body = (
      <>
        <p className="text-sm text-muted">
          Something answers at <span className="font-mono text-xs">{probe.baseUrl}</span> but turns this app away. It is most
          likely an older mahcode. Update it with this command, then restart it.
        </p>
        <Command label="Update" command={INSTALL_COMMAND} />
        <Command label="Restart" command="mahcode server restart" />
        <Waiting text="This page continues by itself once mahcode lets it in." />
        <Actions>{other}</Actions>
      </>
    );
  } else if (device === 'windows') {
    title = 'Windows isn’t supported yet';
    body = (
      <>
        <p className="text-sm text-muted">
          mahcode runs on Mac and Linux. You can use this app on Windows to reach mahcode running on one of those.
        </p>
        <Actions>
          <Button variant="primary" onClick={onOtherComputer}>
            Connect to another computer
          </Button>
        </Actions>
      </>
    );
  } else {
    title = 'mahcode isn’t running on this computer yet';
    body = (
      <>
        <Command label="To install it, run this in a terminal" command={INSTALL_COMMAND} />
        <Command label="Already installed? Start it" command={START_COMMAND} />
        <Waiting text="This page continues by itself once mahcode is running." />
        <Actions>{other}</Actions>
      </>
    );
  }

  return (
    <div className="app-shell scroll-thin overflow-y-auto">
      <main className="pt-safe pb-safe mx-auto flex min-h-full max-w-xl flex-col justify-center gap-4 px-4 py-8 text-center">
        <MahcodeLogo size={52} className="mx-auto" />
        <h1 className="text-xl font-semibold tracking-tight">{title}</h1>
        {body}
      </main>
      {entering && probe.kind === 'token' && (
        <ServerForm
          initial={{ id: '', name: 'Local', baseUrl: probe.baseUrl }}
          onClose={() => setEntering(false)}
          onSave={(draft) => {
            setEntering(false);
            onAddWithToken(draft);
          }}
        />
      )}
    </div>
  );
}

function Actions({ children }: { children: ReactNode }) {
  return <div className="flex flex-wrap justify-center gap-2 pt-2">{children}</div>;
}

function Waiting({ text }: { text: string }) {
  return (
    <p role="status" className="flex items-center justify-center gap-2 text-xs text-muted">
      <Spinner className="h-3.5 w-3.5 motion-reduce:animate-none" />
      {text}
    </p>
  );
}

function Command({ label, command }: { label: string; command: string }) {
  const [copied, setCopied] = useState(false);
  return (
    <div className="space-y-1.5 text-left">
      <p className="text-sm font-medium text-fg">{label}</p>
      <div className="flex items-center gap-1 rounded-lg border border-border bg-surface py-1 pl-3 pr-1">
        <code className="min-w-0 flex-1 font-mono [overflow-wrap:anywhere] text-xs text-fg">{command}</code>
        <IconButton
          label={copied ? 'Copied' : `Copy: ${command}`}
          onClick={() =>
            void copyText(command).then((ok) => {
              setCopied(ok);
              if (ok) setTimeout(() => setCopied(false), 2000);
            })
          }
        >
          {copied ? <Check className="h-4 w-4 text-success" /> : <Copy className="h-4 w-4" />}
        </IconButton>
      </div>
    </div>
  );
}
