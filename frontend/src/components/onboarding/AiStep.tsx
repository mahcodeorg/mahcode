// Step 1: what this computer is ready to run, and what the bot will run on.

import { clsx } from 'clsx';
import { Plug, RefreshCw, Sparkles, KeyRound } from 'lucide-react';
import type { ReactNode } from 'react';
import type { EngineConnectView } from '../../api/engines';
import type { CliEngineId, EngineStatus } from '../../api/onboarding';
import { ConnectProgress } from '../session/ConnectSteps';
import { ModelPicker } from '../session/ModelPicker';
import { EngineIcon } from '../ui/EngineIcon';
import { Button, Spinner } from '../ui/primitives';
import { ChoiceCard, ExternalLink } from './ChoiceCard';
import { KILO_TERMS, NVIDIA_TERMS } from '../utility/utilityNotes';
import type { Choice, ChoiceId } from './setupModel';

const STATUS: Record<EngineStatus, { label: string; tone: string }> = {
  ready: { label: 'Ready', tone: 'border-success/40 bg-success/10 text-success' },
  installed: { label: 'Installed', tone: 'border-border bg-raised text-muted' },
  signed_out: { label: 'Not signed in', tone: 'border-warn/40 bg-warn/10 text-warn' },
  not_found: { label: 'Not installed', tone: 'border-border bg-raised text-muted' },
};

const Command = ({ children }: { children: ReactNode }) => (
  <code className="rounded bg-raised px-1 font-mono text-[11px] text-fg">{children}</code>
);

const terminalLabel = (cmd: string) => (cmd.startsWith('& ') ? 'in PowerShell' : 'in a terminal');

function isCliEngine(id: ChoiceId): id is CliEngineId {
  return id === 'claude-code' || id === 'codex' || id === 'antigravity';
}

/** The one next thing to do, or what picking this means. */
function nextAction(
  choice: Choice,
  looking: boolean,
  connectJob?: EngineConnectView,
  onConnect?: (engine: CliEngineId) => void,
  onCode?: (engine: CliEngineId, code: string) => Promise<unknown>,
): ReactNode {
  const { id, status } = choice;
  // Something to read about a job that succeeded, such as an older token.
  if (connectJob?.phase === 'connected' && connectJob.message) {
    return <span role="status" className="text-warn">{connectJob.message}</span>;
  }
  if ((status === 'ready' || status === 'installed') && !choice.models.length) {
    return looking ? 'Looking for its models…' : 'No models were listed. Check again in a moment.';
  }

  const connecting = connectJob?.phase === 'installing' || connectJob?.phase === 'signing_in';
  const connectControls =
    isCliEngine(id) && onConnect && (status === 'not_found' || status === 'signed_out') ? (
      <div className="mt-1.5 flex flex-wrap items-center gap-2">
        <Button
          type="button"
          variant="primary"
          className="!min-h-[30px] !px-2.5 !py-1 !text-xs"
          onClick={() => onConnect(id)}
          disabled={connecting}
        >
          {connecting ? <Spinner className="h-3.5 w-3.5 motion-reduce:animate-none" /> : <Plug className="h-3.5 w-3.5" aria-hidden />}
          {connecting ? 'Connecting…' : 'Connect'}
        </Button>
        {connecting && connectJob && (
          <ConnectProgress job={connectJob} onCode={onCode && ((code) => onCode(id, code))} />
        )}
        {connectJob?.phase === 'failed' && connectJob.message && (
          <span role="alert" className="text-[11px] text-danger">
            {connectJob.message}
          </span>
        )}
      </div>
    ) : null;

  switch (id) {
    case 'claude-code': {
      const loginCmd = choice.loginCommand ?? 'claude auth login';
      const where = terminalLabel(loginCmd);
      if (status === 'ready') return 'Uses your Claude Code CLI sign-in.';
      if (status === 'signed_out') {
        return (
          <>
            <span>
              Sets up a 1-year Claude Code token automatically, or run <Command>{loginCmd}</Command> {where}.
            </span>
            {connectControls}
          </>
        );
      }
      if (status === 'installed') return <>If chats fail, run <Command>{loginCmd}</Command> {where} on your computer.</>;
      return (
        <>
          <span>
            Uses the Claude Code CLI (not the desktop app). Click Connect to install and sign in, or see{' '}
            <ExternalLink href="https://code.claude.com/docs/en/setup">setup docs</ExternalLink>.
          </span>
          {connectControls}
        </>
      );
    }
    case 'codex': {
      const loginCmd = choice.loginCommand ?? 'codex login';
      const where = terminalLabel(loginCmd);
      if (status === 'ready') return 'Uses your Codex CLI sign-in.';
      if (status === 'signed_out') {
        return (
          <>
            <span>
              Click Connect to sign in, or run <Command>{loginCmd}</Command> {where}.
            </span>
            {connectControls}
          </>
        );
      }
      if (status === 'installed') return <>If chats fail, run <Command>{loginCmd}</Command> {where} on your computer.</>;
      return (
        <>
          <span>
            Uses the Codex CLI. Click Connect to install and sign in, or see{' '}
            <ExternalLink href="https://learn.chatgpt.com/docs/codex/cli">setup docs</ExternalLink>.
          </span>
          {connectControls}
        </>
      );
    }
    case 'antigravity': {
      const loginCmd = choice.loginCommand ?? 'agy login';
      const where = terminalLabel(loginCmd);
      if (status === 'ready') return 'Uses your Antigravity CLI sign-in.';
      if (status === 'signed_out') {
        return (
          <>
            <span>
              Click Connect to sign in, or run <Command>{loginCmd}</Command> {where}.
            </span>
            {connectControls}
          </>
        );
      }
      if (status === 'not_found') {
        return (
          <>
            <span>
              Uses the Antigravity CLI (<Command>agy</Command>, not the desktop app). Click Connect to install and sign in, or see{' '}
              <ExternalLink href="https://antigravity.google/download/">download page</ExternalLink>.
            </span>
            {connectControls}
          </>
        );
      }
      return <>If chats fail, run <Command>{loginCmd}</Command> {where} on your computer.</>;
    }
    case 'api':
      if (status === 'ready') {
        return `${choice.models.length === 1 ? '1 model' : `${choice.models.length} models`} set up. Keys aren’t tested here.`;
      }
      return (
        <>
          <ExternalLink href="https://github.com/mahcodeorg/mahcode#providers--configuration">Add an API key</ExternalLink> on your
          computer, restart mahcode, then check again.
        </>
      );
    case 'free':
      if (status !== 'ready') return 'The free models are turned off or not listed.';
      return (
        <>
          No account needed. Which company runs a free model can change, and it may log what you send and use it to improve its
          services, so don’t use these for private or work code (
          <ExternalLink href={KILO_TERMS}>Kilo</ExternalLink>, <ExternalLink href={NVIDIA_TERMS}>NVIDIA</ExternalLink>).
        </>
      );
  }
}

function icon(id: ChoiceId) {
  if (id === 'api') return <KeyRound className="h-4 w-4 text-muted" aria-hidden />;
  if (id === 'free') return <Sparkles className="h-4 w-4 text-muted" aria-hidden />;
  return <EngineIcon engine={id} className="h-4 w-4" />;
}

export function AiStep({
  choices,
  selected,
  model,
  looking,
  connecting,
  onSelect,
  onModel,
  onRefresh,
  onConnect,
  onCode,
}: {
  choices: Choice[];
  selected: ChoiceId | null;
  model: string | null;
  /** Models or sign-ins are still being looked up. */
  looking: boolean;
  /** Active one-click connect jobs per CLI engine. */
  connecting?: Partial<Record<CliEngineId, EngineConnectView>>;
  onSelect: (choice: Choice) => void;
  onModel: (id: string) => void;
  onRefresh: () => void;
  onConnect?: (engine: CliEngineId) => void;
  onCode?: (engine: CliEngineId, code: string) => Promise<unknown>;
}) {
  const current = choices.find((c) => c.id === selected);
  return (
    <div className="space-y-2">
      <fieldset className="min-w-0 space-y-1.5">
        <legend className="sr-only">What your bot runs on</legend>
        {choices.map((choice) => (
          <ChoiceCard
            key={choice.id}
            name="setup-ai"
            checked={selected === choice.id}
            disabled={!choice.usable}
            onSelect={() => onSelect(choice)}
            title={
              <span className="flex items-center gap-2">
                {icon(choice.id)}
                {choice.title}
              </span>
            }
            badge={
              <span className={clsx('shrink-0 rounded-full border px-2 py-0.5 text-[11px] font-medium', STATUS[choice.status].tone)}>
                {choice.id === 'api' && choice.status === 'not_found' ? 'None yet' : STATUS[choice.status].label}
              </span>
            }
          >
            {nextAction(choice, looking, isCliEngine(choice.id) ? connecting?.[choice.id] : undefined, onConnect, onCode)}
          </ChoiceCard>
        ))}
      </fieldset>
      <div className="flex flex-wrap items-center gap-2">
        {current && (
          <div className="flex min-w-[250px] flex-1 items-center gap-2 text-sm">
            <span className="shrink-0 text-muted">Model</span>
            <div className="min-w-0 rounded-lg border border-border bg-surface px-1">
              <ModelPicker models={current.models} value={model} onChange={onModel} placement="up" />
            </div>
          </div>
        )}
        <Button variant="ghost" className="ml-auto" onClick={onRefresh} disabled={looking}>
          {looking ? <Spinner className="motion-reduce:animate-none" /> : <RefreshCw className="h-4 w-4" aria-hidden />} Check again
        </Button>
      </div>
    </div>
  );
}
