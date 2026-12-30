import { clsx } from 'clsx';
import { HelpCircle, ShieldAlert } from 'lucide-react';
import { useState } from 'react';
import type { PermissionDecision, PermissionRequestedMessage } from '../../api/types';
import { composeAnswer } from '../../session/answer';
import type { PendingQuestion } from '../../session/state';
import { Button } from '../ui/primitives';

export function QuestionPrompt({ question, onAnswer }: { question: PendingQuestion; onAnswer: (answer: string) => void }) {
  const [selected, setSelected] = useState<number[]>(() =>
    question.options.map((o, i) => (o.recommended ? i : -1)).filter((i) => i >= 0).slice(0, question.multi ? undefined : 1),
  );
  const [text, setText] = useState('');
  const answer = composeAnswer(question.options, selected, text);

  const toggle = (index: number) => {
    setSelected((current) => {
      if (!question.multi) return current.includes(index) ? [] : [index];
      return current.includes(index) ? current.filter((i) => i !== index) : [...current, index].sort((a, b) => a - b);
    });
  };

  return (
    <div className="rounded-xl border border-accent/40 bg-accent/5 p-3 sm:p-4">
      <div className="mb-3 flex gap-2">
        <HelpCircle className="mt-0.5 h-4 w-4 shrink-0 text-accent" />
        <p className="whitespace-pre-wrap text-sm font-medium">{question.question}</p>
      </div>
      {question.options.length > 0 && (
        <div className="mb-3 space-y-1.5" role={question.multi ? 'group' : 'radiogroup'}>
          {question.options.map((option, index) => {
            const on = selected.includes(index);
            return (
              <button
                key={`${option.label}-${index}`}
                type="button"
                role={question.multi ? 'checkbox' : 'radio'}
                aria-checked={on}
                onClick={() => toggle(index)}
                className={clsx(
                  'flex min-h-[44px] w-full items-start gap-3 rounded-lg border px-3 py-2 text-left transition-colors',
                  on ? 'border-accent bg-surface' : 'border-border bg-surface/60 hover:bg-surface',
                )}
              >
                <span
                  className={clsx(
                    'mt-1 flex h-4 w-4 shrink-0 items-center justify-center border',
                    question.multi ? 'rounded' : 'rounded-full',
                    on ? 'border-accent bg-accent' : 'border-faint',
                  )}
                >
                  {on && <span className={clsx('bg-accent-fg', question.multi ? 'h-2 w-2 rounded-sm' : 'h-1.5 w-1.5 rounded-full')} />}
                </span>
                <span className="min-w-0">
                  <span className="block text-sm font-medium">
                    {option.label}
                    {option.recommended && <span className="ml-2 text-xs font-normal text-accent">recommended</span>}
                  </span>
                  {option.description && <span className="block text-xs text-muted">{option.description}</span>}
                </span>
              </button>
            );
          })}
        </div>
      )}
      <textarea
        value={text}
        onChange={(e) => setText(e.target.value)}
        rows={2}
        placeholder="Type your own answer (optional)"
        className="mb-3 w-full resize-none rounded-lg border border-border bg-surface px-3 py-2 text-[16px] placeholder:text-faint focus:border-accent focus:outline-none sm:text-sm"
      />
      <div className="flex justify-end">
        <Button variant="primary" disabled={!answer} onClick={() => onAnswer(answer)}>
          Submit answer
        </Button>
      </div>
    </div>
  );
}

export function PermissionPrompt({
  prompt,
  onDecide,
}: {
  prompt: PermissionRequestedMessage;
  onDecide: (decision: PermissionDecision) => void;
}) {
  if (prompt.capability === 'automation' || prompt.capability === 'shell') {
    const isShell = prompt.capability === 'shell';
    const hasCommand = Boolean(prompt.detail && prompt.detail.trim().length > 0);
    return (
      <div className="rounded-xl border border-warn/50 bg-warn/5 p-3 sm:p-4">
        <div className="mb-2 flex gap-2">
          <ShieldAlert className="mt-0.5 h-4 w-4 shrink-0 text-warn" />
          <div className="min-w-0 flex-1 text-sm">
            <p className="font-medium">
              {isShell ? (
                <>
                  <span className="font-mono">{prompt.tool_name}</span> wants to run a command
                </>
              ) : prompt.tool_name === 'send_telegram' ? (
                'The bot wants to send files to Telegram'
              ) : (
                'The agent wants to change an automation'
              )}
            </p>
            {isShell ? (
              <>
                {hasCommand ? (
                  <pre className="mt-2 max-h-72 overflow-auto whitespace-pre-wrap break-words rounded-lg bg-raised p-2 font-mono text-xs text-muted">
                    {prompt.detail}
                  </pre>
                ) : (
                  <p className="mt-2 text-xs text-muted">Command was not sent.</p>
                )}
                <p className="mt-1.5 break-all font-mono text-xs text-muted">{prompt.canonical_target}</p>
              </>
            ) : (
              <pre className="mt-2 max-h-72 overflow-auto whitespace-pre-wrap break-words rounded-lg bg-raised p-2 font-mono text-xs text-muted">
                {prompt.detail || prompt.canonical_target}
              </pre>
            )}
          </div>
        </div>
        <div className="flex flex-wrap justify-end gap-2">
          <Button variant="ghost" onClick={() => onDecide('deny')}>
            Deny
          </Button>
          <Button variant="primary" onClick={() => onDecide('allow_once')}>
            Approve once
          </Button>
        </div>
      </div>
    );
  }
  return (
    <div className="rounded-xl border border-warn/50 bg-warn/5 p-3 sm:p-4">
      <div className="mb-2 flex gap-2">
        <ShieldAlert className="mt-0.5 h-4 w-4 shrink-0 text-warn" />
        <div className="min-w-0 text-sm">
          <p className="font-medium">
            <span className="font-mono">{prompt.tool_name}</span> wants {prompt.capability} access outside the workspace
          </p>
          <p className="mt-1 break-all font-mono text-xs text-muted">{prompt.canonical_target}</p>
        </div>
      </div>
      <div className="flex flex-wrap justify-end gap-2">
        <Button variant="ghost" onClick={() => onDecide('deny')}>
          Deny
        </Button>
        <Button onClick={() => onDecide('allow_directory')} title={prompt.suggested_directory}>
          Allow directory
        </Button>
        <Button variant="primary" onClick={() => onDecide('allow_once')}>
          Allow once
        </Button>
      </div>
    </div>
  );
}
