// Step 1: what this computer is ready to run, and what the bot will run on.

import { clsx } from 'clsx';
import { RefreshCw, Sparkles, KeyRound } from 'lucide-react';
import type { ReactNode } from 'react';
import type { EngineStatus } from '../../api/onboarding';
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
  not_found: { label: 'Not found', tone: 'border-border bg-raised text-muted' },
};

const Command = ({ children }: { children: ReactNode }) => (
  <code className="rounded bg-raised px-1 font-mono text-[11px] text-fg">{children}</code>
);

const terminalLabel = (cmd: string) => (cmd.startsWith('& ') ? 'in PowerShell' : 'in a terminal');

/** The one next thing to do, or what picking this means. */
function nextAction(choice: Choice, looking: boolean): ReactNode {
  const { id, status } = choice;
  if ((status === 'ready' || status === 'installed') && !choice.models.length) {
    return looking ? 'Looking for its models…' : 'No models were listed. Check again in a moment.';
  }
  switch (id) {
    case 'claude-code': {
      const loginCmd = choice.loginCommand ?? 'claude auth login';
      const where = terminalLabel(loginCmd);
      if (status === 'ready') return 'Uses your Claude sign-in.';
      if (status === 'signed_out') {
        return (
          <>
            Run <Command>{loginCmd}</Command> {where} on your computer, then check again.
          </>
        );
      }
      if (status === 'installed') return <>If chats fail, run <Command>{loginCmd}</Command> {where} on your computer.</>;
      return <><ExternalLink href="https://code.claude.com/docs/en/setup">Install Claude Code</ExternalLink>, sign in, then check again.</>;
    }
    case 'codex': {
      const loginCmd = choice.loginCommand ?? 'codex login';
      const where = terminalLabel(loginCmd);
      if (status === 'ready') return 'Uses your Codex sign-in.';
      if (status === 'signed_out') {
        return (
          <>
            Run <Command>{loginCmd}</Command> {where} on your computer, then check again.
          </>
        );
      }
      if (status === 'installed') return <>If chats fail, run <Command>{loginCmd}</Command> {where} on your computer.</>;
      return <><ExternalLink href="https://learn.chatgpt.com/docs/codex/cli">Install Codex</ExternalLink>, sign in, then check again.</>;
    }
    case 'antigravity': {
      const loginCmd = choice.loginCommand ?? 'agy login';
      const where = terminalLabel(loginCmd);
      if (status === 'ready') return 'Uses your Antigravity sign-in.';
      if (status === 'signed_out') {
        return (
          <>
            Run <Command>{loginCmd}</Command> {where} on your computer, then check again.
          </>
        );
      }
      if (status === 'not_found') {
        return <><ExternalLink href="https://antigravity.google/download/">Install Antigravity</ExternalLink>, sign in, then check again.</>;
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
          No account needed. The companies behind them may record what you send, so don’t use them for private or work code (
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
  onSelect,
  onModel,
  onRefresh,
}: {
  choices: Choice[];
  selected: ChoiceId | null;
  model: string | null;
  /** Models or sign-ins are still being looked up. */
  looking: boolean;
  onSelect: (choice: Choice) => void;
  onModel: (id: string) => void;
  onRefresh: () => void;
}) {
  const current = choices.find((c) => c.id === selected);
  return (
    <div className="space-y-2">
      <fieldset className="space-y-1.5">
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
            {nextAction(choice, looking)}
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
