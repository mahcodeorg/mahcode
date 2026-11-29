import { TUI_SIDEBAR_ITEMS, WORKSPACE_DIFF_ROWS } from '../../content/mockData';

export function TuiWorkspaceMock() {
  return (
    <div className="mock-shell mock-tui" aria-label="mahcode Ratatui terminal UI preview">
      <div className="mock-tui__topbar">
        <span className="mock-tui__cmd">mc --project ~/work/api-gateway</span>
        <span className="mock-tui__meta">18.4 MB RSS · 42k/200k ctx · relay online</span>
      </div>

      <div className="mock-tui__grid">
        <div className="mock-tui__pane mock-tui__pane--sessions">
          <div className="mock-tui__pane-title">Sessions</div>
          <div className="mock-tui__session-list">
            {TUI_SIDEBAR_ITEMS.map((item) => (
              <div
                key={item.label}
                className={
                  item.status === 'run'
                    ? 'mock-tui__session mock-tui__session--active'
                    : 'mock-tui__session'
                }
              >
                <span className="mock-tui__session-name">{item.label}</span>
                <span className="mock-tui__session-model">{item.model}</span>
              </div>
            ))}
          </div>
        </div>

        <div className="mock-tui__pane mock-tui__pane--main">
          <div className="mock-tui__pane-title">
            <span>Transcript · worktree/rate-limit</span>
            <span className="mock-tui__accent">Running 18s</span>
          </div>

          <div className="mock-tui__drawer">
            <span className="mock-tui__accent">▸ Thinking</span>
            <span className="mock-tui__dim">4.2s · inspecting auth middleware &amp; retry headers</span>
          </div>

          <div className="mock-tui__card">
            <div className="mock-tui__card-head">
              <span>[Edit] src/middleware/rate_limit.rs</span>
              <span className="mock-diff-stats">
                <span className="mock-diff-stats__add">+2</span>{' '}
                <span className="mock-diff-stats__del">−1</span>
              </span>
            </div>
            <div className="mock-diff-body">
              {WORKSPACE_DIFF_ROWS.map((row) => (
                <div
                  key={row.num}
                  className={
                    row.type === 'add'
                      ? 'mock-diff-row mock-diff-row--add'
                      : row.type === 'del'
                        ? 'mock-diff-row mock-diff-row--del'
                        : 'mock-diff-row'
                  }
                >
                  <span className="mock-diff-gutter">{row.num}</span>
                  <span>{row.text}</span>
                </div>
              ))}
            </div>
          </div>

          <div className="mock-tui__drawer">
            <span className="mock-tui__ok">✓ Shell</span>
            <span className="mock-tui__dim">cargo test --package api-gateway (4.2s)</span>
          </div>

          <div className="mock-tui__prompt">
            <span className="mock-tui__accent">&gt;</span>
            <span>/models · /handoff · /compact · Tab switch focus · Esc abort</span>
          </div>
        </div>

        <div className="mock-tui__pane mock-tui__pane--telemetry">
          <div className="mock-tui__pane-title">Telemetry</div>
          <div className="mock-tui__kv">
            <span>Engine</span>
            <span>claude-code/opus</span>
          </div>
          <div className="mock-tui__kv">
            <span>Subagent</span>
            <span>audit-headers (11s)</span>
          </div>
          <div className="mock-tui__kv">
            <span>MCP</span>
            <span>postgres · github · rust</span>
          </div>
          <div className="mock-tui__kv">
            <span>Relay</span>
            <span className="mock-tui__ok">Noise IK · 2 devices</span>
          </div>
        </div>
      </div>
    </div>
  );
}
