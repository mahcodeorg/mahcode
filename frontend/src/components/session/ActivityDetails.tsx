import { useContext } from 'react';
import { formatDuration, prettyJson } from '../../lib/format';
import { commandOf, type Activity } from '../../session/activity';
import { processMeta } from '../../session/processModel';
import { ProcessChip } from './processes/ProcessChip';
import { engineLabel, ProcessLinkContext } from './processes/parts';
import { Section } from './tools/parts';

/** What the activity line stands for, in full: looks like an opened tool row. */
export function ActivityDetails({ id, activity, now }: { id: string; activity: Activity; now: number }) {
  const links = useContext(ProcessLinkContext);
  const cards = activity.cards ?? [];
  const processes = activity.processes ?? [];
  const several = cards.length + processes.length > 1;
  return (
    <div
      id={id}
      data-testid="activity-details"
      className="scroll-thin ml-[2px] mt-1.5 max-h-[60vh] scroll-mb-6 space-y-3 overflow-y-auto border-l-2 border-border pl-4"
    >
      {cards.map((card) => {
        const command = commandOf(card);
        const started = card.startedAt ?? card.child?.startedAt;
        return (
          <div key={card.callId} className="min-w-0">
            {(several || links?.byCallId(card.callId)) && (
              <div className="mb-1 flex items-center gap-2 text-xs text-faint">
                <span className="min-w-0 truncate">{command !== null ? 'Command' : card.name}</span>
                {several && started !== undefined && <span className="tabular-nums">{formatDuration(now - started)}</span>}
                <ProcessChip callId={card.callId} />
              </div>
            )}
            {command !== null ? (
              <Section label="Command" copyValue={command}>{`$ ${command}`}</Section>
            ) : (
              <Section label={`${card.name} arguments`}>{prettyJson(card.args)}</Section>
            )}
          </div>
        );
      })}
      {processes.map((process) => (
        <div key={process.id} className="min-w-0">
          <div className="mb-1 flex items-center gap-2 text-xs text-faint">
            <span>{engineLabel(process)}</span>
            <span className="tabular-nums">{processMeta(process, now)}</span>
            {links && (
              <button type="button" className="rounded px-1 font-medium text-accent touch:min-h-[32px]" onClick={() => links.open(process.id)}>
                Open log
              </button>
            )}
          </div>
          <Section label="Command" copyValue={process.command}>{`$ ${process.command}`}</Section>
        </div>
      ))}
    </div>
  );
}
