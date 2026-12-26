// Step 2: the small model that works in the background, and where its text goes.

import type { ModelInfo } from '../../api/types';
import { ModelPicker, shortModelName } from '../session/ModelPicker';
import { Spinner } from '../ui/primitives';
import { ChoiceCard, ExternalLink } from './ChoiceCard';
import { apiModels, privacyNote, type Draft } from './setupModel';

export type Check = 'checking' | 'ok' | 'failed' | undefined;

function Privacy({ model }: { model: string }) {
  const note = privacyNote(model);
  return (
    <p>
      {note.text}
      {note.links.map((link) => (
        <span key={link.href}>
          {' '}
          <ExternalLink href={link.href}>{link.label}</ExternalLink>.
        </span>
      ))}
    </p>
  );
}

function CheckLine({ state }: { state: Check }) {
  return (
    <p role="status" className="flex items-center gap-1.5 empty:hidden">
      {state === 'checking' && (
        <>
          <Spinner className="h-3 w-3 motion-reduce:animate-none" /> Checking that it answers…
        </>
      )}
      {state === 'ok' && <span className="text-success">It answered just now.</span>}
      {state === 'failed' && (
        <span className="text-warn">
          It didn’t answer just now. Check that computer’s internet connection or choose another.
        </span>
      )}
    </p>
  );
}

export function HelperStep({
  helper,
  otherModel,
  freeModel,
  current,
  defaultModel,
  models,
  check,
  onHelper,
  onOtherModel,
}: {
  helper: Draft['helper'];
  otherModel: string | null;
  freeModel: string | null;
  /** The helper already chosen on this computer. */
  current: string | null;
  defaultModel: string | null;
  models: ModelInfo[];
  check: (model: string) => Check;
  onHelper: (helper: Draft['helper']) => void;
  onOtherModel: (id: string) => void;
}) {
  const others = apiModels(models);
  return (
    <div className="space-y-2">
      <p className="text-sm leading-relaxed text-muted">
        mahcode uses a second, small model in the background to shorten long chats and keep your bot’s notes. It
        runs often, so a free or cheap one is a good choice.
      </p>
      <fieldset className="space-y-1.5">
        <legend className="sr-only">Helper model</legend>
        {current && (
          <ChoiceCard
            name="setup-helper"
            checked={helper === 'keep'}
            onSelect={() => onHelper('keep')}
            title={`Keep ${shortModelName(current, models)}`}
          >
            <Privacy model={current} />
          </ChoiceCard>
        )}
        {freeModel && (
          <ChoiceCard
            name="setup-helper"
            checked={helper === 'free'}
            onSelect={() => onHelper('free')}
            title={shortModelName(freeModel, models)}
            badge={<span className="shrink-0 text-[11px] font-medium text-accent">Free, suggested</span>}
          >
            <Privacy model={freeModel} />
            {helper === 'free' && <CheckLine state={check(freeModel)} />}
          </ChoiceCard>
        )}
        {others.length > 0 && (
          <ChoiceCard name="setup-helper" checked={helper === 'other'} onSelect={() => onHelper('other')} title="A model from your providers">
            {helper === 'other' ? (
              <>
                <div className="w-fit max-w-full rounded-lg border border-border bg-surface px-1">
                  <ModelPicker models={others} value={otherModel} onChange={onOtherModel} placement="down" nativeOnly />
                </div>
                {otherModel && (
                  <>
                    <Privacy model={otherModel} />
                    <CheckLine state={check(otherModel)} />
                  </>
                )}
              </>
            ) : (
              'Use one you already have a key for.'
            )}
          </ChoiceCard>
        )}
        <ChoiceCard name="setup-helper" checked={helper === 'later'} onSelect={() => onHelper('later')} title="Decide later">
          {defaultModel ? (
            <>
              <p>
                Until you choose in Settings, mahcode uses <strong className="font-medium text-fg">{shortModelName(defaultModel, models)}</strong> for
                this.
              </p>
              {helper === 'later' && (
                <>
                  <Privacy model={defaultModel} />
                  <CheckLine state={check(defaultModel)} />
                </>
              )}
            </>
          ) : (
            'No default model is set, so long chats aren’t shortened and notes aren’t kept until you choose.'
          )}
        </ChoiceCard>
      </fieldset>
      {others.length === 0 && (
        <p className="text-xs text-muted">
          Claude Code, Codex and Antigravity can’t do this job: mahcode can only run whole chats on them.
        </p>
      )}
    </div>
  );
}
