import { useState } from 'react';
import { MOCK_AUTOMATIONS, type MockAutomationRow } from '../../content/mockData';

export function AutomationsMock() {
  const [rows, setRows] = useState<MockAutomationRow[]>(MOCK_AUTOMATIONS);

  const toggleRow = (id: string) => {
    setRows((prev) =>
      prev.map((row) =>
        row.id === id
          ? {
              ...row,
              enabled: !row.enabled,
              nextRun: !row.enabled ? 'scheduled' : 'Paused',
            }
          : row,
      ),
    );
  };

  const active = rows.filter((a) => a.enabled);
  const paused = rows.filter((a) => !a.enabled);

  const renderGroup = (label: string, items: MockAutomationRow[]) => (
    <>
      <div className="mock-group-label">
        {label} · {items.length}
      </div>
      <div className="mock-auto-list">
        {items.map((item) => (
          <div key={item.id} className="mock-auto-row">
            <div className="mock-auto-row__info">
              <div className="mock-auto-row__name">{item.name}</div>
              <div className="mock-auto-row__meta">
                {item.project} · {item.schedule} · {item.enabled ? `next ${item.nextRun}` : 'Paused'}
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
              <button
                type="button"
                role="switch"
                aria-checked={item.enabled}
                aria-label={`Toggle ${item.name}`}
                className={item.enabled ? 'mock-toggle mock-toggle--on' : 'mock-toggle'}
                onClick={() => toggleRow(item.id)}
              >
                <span className="mock-toggle__thumb" />
              </button>
            </div>
          </div>
        ))}
      </div>
    </>
  );

  return (
    <div className="mock-shell mock-automations" aria-label="Scheduled automations list preview">
      {renderGroup('Active', active)}
      {paused.length > 0 ? renderGroup('Paused', paused) : null}
    </div>
  );
}
