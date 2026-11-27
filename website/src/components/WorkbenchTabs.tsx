import { useState } from 'react';
import { CodeFrame } from './CodeFrame';
import {
  AUTOMATION_SNIPPET,
  BROWSER_SNIPPET,
  SECURITY_CONTROLS,
} from '../content/capabilities';

type TabKey = 'automations' | 'browser' | 'security';

const TABS: { key: TabKey; label: string }[] = [
  { key: 'automations', label: 'Automations' },
  { key: 'browser', label: 'Browser Control' },
  { key: 'security', label: 'Security' },
];

export function WorkbenchTabs() {
  const [active, setActive] = useState<TabKey>('automations');

  return (
    <div>
      <div className="tab-strip" role="tablist" aria-label="Daemon subsystems">
        {TABS.map((tab) => (
          <button
            key={tab.key}
            type="button"
            role="tab"
            className="tab-btn"
            aria-selected={active === tab.key}
            onClick={() => setActive(tab.key)}
          >
            {tab.label}
          </button>
        ))}
      </div>

      {active === 'automations' ? (
        <div className="split-grid" role="tabpanel">
          <div>
            <h3>Scheduled prompts with approval &amp; TTL</h3>
            <p className="panel__body">
              Define cron, interval (≥ 300 s), or one-shot prompts from chat, the Web UI, MCP, or REST.
              Chat-created schedules show an approval prompt with the plain-English schedule and next
              run before saving. Sessions can auto-delete after 5 minutes to 90 days of inactivity,
              with overlap (skip/allow) and catch-up (skip/run_once) controls.
            </p>
          </div>
          <CodeFrame
            label="POST /api/automations"
            status="cron · DST-aware"
            code={AUTOMATION_SNIPPET}
          />
        </div>
      ) : null}

      {active === 'browser' ? (
        <div className="split-grid" role="tabpanel">
          <div>
            <h3>Optional Chrome/Chromium control via CDP</h3>
            <p className="panel__body">
              Disabled in default builds and inert until installed. Compiled with{' '}
              <span className="mono">MAHCODE_FEATURES=browser</span>, agents drive your real tabs
              inside a purple <span className="mono">mahcode</span> tab group over native messaging
              and CDP. Supports domain policies, <span className="mono">[redacted]</span> password
              masking, external browser pinning (<span className="mono">pin_browser</span>), and a
              direct non-LLM API for OOPIF frames and waits.
            </p>
          </div>
          <CodeFrame
            label="mahcode browser"
            status="optional feature"
            code={BROWSER_SNIPPET}
          />
        </div>
      ) : null}

      {active === 'security' ? (
        <div className="panel-grid" role="tabpanel">
          {SECURITY_CONTROLS.map((item) => (
            <article key={item.title} className="panel">
              <h3 className="panel__title">{item.title}</h3>
              <p className="panel__body">{item.detail}</p>
            </article>
          ))}
        </div>
      ) : null}
    </div>
  );
}
