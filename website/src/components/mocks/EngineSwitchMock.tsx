import { useState } from 'react';
import { ArrowRightLeft, Check } from 'lucide-react';
import { ENGINE_SWITCH_OPTIONS, type EngineOption } from '../../content/mockData';

export function EngineSwitchMock() {
  const [selected, setSelected] = useState<EngineOption['id']>('codex');
  const [strategy, setStrategy] = useState<'as_is' | 'summarize'>('as_is');
  const current =
    ENGINE_SWITCH_OPTIONS.find((item) => item.id === selected) ?? ENGINE_SWITCH_OPTIONS[2]!;

  return (
    <div className="mock-shell mock-switch" aria-label="Cross-engine session switch preview">
      <div className="mock-engine-tabs mock-engine-tabs--4" role="tablist" aria-label="Select engine">
        {ENGINE_SWITCH_OPTIONS.map((opt) => (
          <button
            key={opt.id}
            type="button"
            role="tab"
            aria-selected={opt.id === selected}
            className="mock-engine-tab"
            onClick={() => setSelected(opt.id)}
          >
            {opt.label}
          </button>
        ))}
      </div>

      <div className="mock-migration-card">
        <div className="mock-migration-card__route">
          <ArrowRightLeft size={14} aria-hidden="true" />
          <span>{current.cardHeadline}</span>
        </div>

        <div className="mock-subagent-row__task">{current.note}</div>

        <div className="mock-strategy-pills" role="group" aria-label="Migration strategy">
          <button
            type="button"
            className={
              strategy === 'as_is'
                ? 'mock-strategy-pill mock-strategy-pill--active'
                : 'mock-strategy-pill'
            }
            onClick={() => setStrategy('as_is')}
          >
            Carry history as-is
          </button>
          <button
            type="button"
            className={
              strategy === 'summarize'
                ? 'mock-strategy-pill mock-strategy-pill--active'
                : 'mock-strategy-pill'
            }
            onClick={() => setStrategy('summarize')}
          >
            Summarize with /handoff
          </button>
        </div>
      </div>

      <div className="mock-quiet-row">
        <Check size={12} aria-hidden="true" />
        <span>Session ID preserved</span>
        <span className="mock-quiet-row__cmd">9f4c2a1b · model={current.model}</span>
      </div>
    </div>
  );
}
