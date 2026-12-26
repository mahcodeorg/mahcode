// Step 2: the utility models that work in the background, and who gets that text.

import type { ModelInfo } from '../../api/types';
import { shortModelName } from '../session/ModelPicker';
import { recordsText } from '../utility/utilityNotes';
import { UtilityPanel, type Check } from '../utility/UtilityPanel';
import { apiModels } from './setupModel';

export function UtilityStep({
  general,
  privateModel,
  same,
  personalPrivate,
  defaultModel,
  free,
  models,
  check,
  onGeneral,
  onPrivate,
  onSame,
  onPersonalPrivate,
}: {
  general: string | null;
  privateModel: string | null;
  same: boolean;
  personalPrivate: boolean;
  /** The user's own default model, which does General work until one is chosen. */
  defaultModel: string | null;
  free: string[];
  models: ModelInfo[];
  check: (model: string) => Check;
  onGeneral: (model: string | null) => void;
  onPrivate: (model: string | null) => void;
  onSame: (same: boolean) => void;
  onPersonalPrivate: (on: boolean) => void;
}) {
  const recording = general !== null && recordsText(general);
  return (
    <div className="space-y-3">
      <div className="space-y-1.5 text-sm leading-relaxed text-muted">
        <p>
          This is a big part of how mahcode works. A utility model works in the background: it shortens long chats so
          they can keep going, writes your bot’s notes so it remembers things, and prepares handoffs to a fresh chat.
          A better one means long chats hold up better.
        </p>
        <p>
          There are two, so you decide who sees what, and each bot uses one of them. This only chooses who gets that
          background work. A chat itself still goes to the model it runs on.
        </p>
        <p>
          Either can stay empty. Without one, long chats of the bots using it aren’t shortened and they keep no notes
          until you choose.
          {defaultModel && ` Until you choose a General one, your default model ${shortModelName(defaultModel, models)} does that work.`}
        </p>
      </div>
      <div className="grid gap-3 md:grid-cols-2">
        <UtilityPanel
          section="general"
          value={general}
          models={models}
          free={free}
          check={general ? check(general) : undefined}
          onChange={onGeneral}
        />
        <UtilityPanel
          section="private"
          value={privateModel}
          models={models}
          check={privateModel ? check(privateModel) : undefined}
          disabled={same && !recording && general !== null}
          onChange={onPrivate}
        />
      </div>
      <div className="space-y-1.5 text-sm text-fg">
        <label className="flex items-start gap-2">
          <input
            type="checkbox"
            checked={same && !recording}
            disabled={recording}
            onChange={(e) => onSame(e.target.checked)}
            className="mt-1 h-4 w-4 shrink-0 accent-[rgb(var(--accent))]"
          />
          <span>
            Use the same model for both
            {recording && (
              <span className="block text-xs text-muted">
                Not possible with a free model that records what it is sent.
              </span>
            )}
          </span>
        </label>
        {privateModel && (
          <label className="flex items-start gap-2">
            <input
              type="checkbox"
              checked={personalPrivate}
              onChange={(e) => onPersonalPrivate(e.target.checked)}
              className="mt-1 h-4 w-4 shrink-0 accent-[rgb(var(--accent))]"
            />
            <span>New personal bots use Private</span>
          </label>
        )}
      </div>
      {apiModels(models).length === 0 && (
        <p className="text-xs text-muted">
          Claude Code, Codex and Antigravity can’t do this job: mahcode can only run whole chats on them.
        </p>
      )}
    </div>
  );
}
