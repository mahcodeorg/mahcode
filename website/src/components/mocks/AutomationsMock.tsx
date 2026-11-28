import { MOCK_AUTOMATIONS } from '../../content/mockData';

export function AutomationsMock() {
  const active = MOCK_AUTOMATIONS.filter((a) => a.enabled);
  const paused = MOCK_AUTOMATIONS.filter((a) => !a.enabled);

  return (
    <div className="mock-shell mock-automations" aria-label="Scheduled automations list preview">
      <div className="mock-group-label">Active · {active.length}</div>
      <div className="mock-auto-list">
        {active.map((item) => (
          <div key={item.name} className="mock-auto-row">
            <div className="mock-auto-row__info">
              <div className="mock-auto-row__name">{item.name}</div>
              <div className="mock-auto-row__meta">
                {item.project} · {item.schedule} · next {item.nextRun}
              </div>
            </div>
            <div className="mock-auto-row__right">
              <div className="mock-run-dots" aria-label="Recent runs">
                {item.runs.map((run, idx) => (
                  <span
                    key={idx}
                    className={run === 'ok' ? 'mock-dot mock-dot--ok' : 'mock-dot mock-dot--err'}
                    aria-hidden="true"
                  />
                ))}
              </div>
              <div className="mock-toggle mock-toggle--on" aria-hidden="true">
                <span className="mock-toggle__thumb" />
              </div>
            </div>
          </div>
        ))}
      </div>

      <div className="mock-group-label">Paused · {paused.length}</div>
      <div className="mock-auto-list">
        {paused.map((item) => (
          <div key={item.name} className="mock-auto-row">
            <div className="mock-auto-row__info">
              <div className="mock-auto-row__name">{item.name}</div>
              <div className="mock-auto-row__meta">
                {item.project} · {item.schedule} · {item.nextRun}
              </div>
            </div>
            <div className="mock-auto-row__right">
              <div className="mock-run-dots" aria-label="Recent runs">
                {item.runs.map((run, idx) => (
                  <span
                    key={idx}
                    className={run === 'ok' ? 'mock-dot mock-dot--ok' : 'mock-dot mock-dot--err'}
                    aria-hidden="true"
                  />
                ))}
              </div>
              <div className="mock-toggle" aria-hidden="true">
                <span className="mock-toggle__thumb" />
              </div>
            </div>
          </div>
        ))}
      </div>
    </div>
  );
}
