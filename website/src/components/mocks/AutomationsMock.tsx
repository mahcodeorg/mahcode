import { CalendarClock, Check, Pause, Play } from 'lucide-react';
import { BotAvatar } from '../BotAvatar';

const BOT_SCHEDULES = [
  {
    id: 'pr-triage',
    bot: 'Repo Maintainer',
    avatar: 'shiba' as const,
    schedule: 'Daily · 09:00',
    nextRun: 'in 14h',
    target: 'target_bot_id: repo-maintainer',
    enabled: true,
    runs: ['ok', 'ok', 'ok', 'ok', 'ok'] as const,
  },
  {
    id: 'release-notes',
    bot: 'Release Scout',
    avatar: 'arctic-fox' as const,
    schedule: 'Weekdays · 18:00',
    nextRun: 'in 2h 10m',
    target: 'target_bot_id: release-scout',
    enabled: true,
    runs: ['ok', 'err', 'ok', 'ok', 'ok'] as const,
  },
  {
    id: 'digest',
    bot: 'Field Notes',
    avatar: 'capybara' as const,
    schedule: 'Fridays · 16:00',
    nextRun: 'Paused',
    target: 'target_bot_id: field-notes',
    enabled: false,
    runs: ['ok', 'ok', 'ok'] as const,
  },
];

export function AutomationsMock() {
  return (
    <div className="mock-automations" aria-label="Schedules that deliver into specific bots">
      <div className="mock-automations__head">
        <span>
          <CalendarClock size={13} aria-hidden="true" /> Bot schedules
        </span>
        <span className="mock-chip mock-chip--accent">create_automation</span>
      </div>

      <div className="mock-automations__rows">
        {BOT_SCHEDULES.map((row) => (
          <div key={row.id} className="mock-automation-row">
            <BotAvatar slug={row.avatar} size={32} mood={row.enabled ? 'idle' : 'sleepy'} />
            <div className="mock-automation-row__main">
              <div className="mock-automation-row__top">
                <span className="mock-automation-row__name">{row.bot}</span>
                <span className="mock-automation-row__next">{row.nextRun}</span>
              </div>
              <div className="mock-automation-row__schedule">{row.schedule}</div>
              <code className="mock-automation-row__target">{row.target}</code>
            </div>
            <div className="mock-automation-row__side">
              <span
                className={
                  row.enabled
                    ? 'mock-automation-row__toggle mock-automation-row__toggle--on'
                    : 'mock-automation-row__toggle'
                }
              >
                {row.enabled ? <Play size={11} aria-hidden="true" /> : <Pause size={11} aria-hidden="true" />}
              </span>
              <span className="mock-automation-row__runs" aria-hidden="true">
                {row.runs.map((r, i) => (
                  <span
                    key={i}
                    className={
                      r === 'ok'
                        ? 'mock-automation-run mock-automation-run--ok'
                        : 'mock-automation-run mock-automation-run--err'
                    }
                  >
                    {r === 'ok' ? <Check size={9} /> : <span>!</span>}
                  </span>
                ))}
              </span>
            </div>
          </div>
        ))}
      </div>
    </div>
  );
}
