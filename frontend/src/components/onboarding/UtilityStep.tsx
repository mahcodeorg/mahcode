// Step 2: the utility models that work in the background, and who gets that text.

import type { ModelInfo } from '../../api/types';
import { shortModelName } from '../session/ModelPicker';
import { recordsText } from '../utility/utilityNotes';
import { SectionTile } from '../utility/sectionIdentity';
import { PANELS_CLASS, UtilityPanel, type CheckState } from '../utility/UtilityPanel';
import { UTILITY_INTRO } from '../utility/utilityText';
import { WhyItMatters } from '../utility/WhyItMatters';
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
  check: (model: string) => CheckState;
  onGeneral: (model: string | null) => void;
  onPrivate: (model: string | null) => void;
  onSame: (same: boolean) => void;
  onPersonalPrivate: (on: boolean) => void;
}) {
  const recording = general !== null && recordsText(general);
  return (
    <div className="space-y-3">
      <p className="text-sm leading-snug text-muted">{UTILITY_INTRO}</p>
      <WhyItMatters />
      <div className={PANELS_CLASS.md}>
        <UtilityPanel
          section="general"
          value={general}
          models={models}
          free={free}
          standIn={defaultModel ? shortModelName(defaultModel, models) : null}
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
      <div className="text-sm leading-snug text-fg">
        <label className="flex min-h-[44px] cursor-pointer items-center gap-2.5 can-hover:min-h-[32px]">
          <input
            type="checkbox"
            checked={same && !recording}
            disabled={recording}
            onChange={(e) => onSame(e.target.checked)}
            className="h-4 w-4 shrink-0 accent-[rgb(var(--accent))]"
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
          <label className="flex min-h-[44px] cursor-pointer items-center gap-2.5 can-hover:min-h-[32px]">
            <input
              type="checkbox"
              checked={personalPrivate}
              onChange={(e) => onPersonalPrivate(e.target.checked)}
              className="h-4 w-4 shrink-0 accent-[rgb(var(--accent))]"
            />
            <SectionTile section="private" className="h-6 w-6" />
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
