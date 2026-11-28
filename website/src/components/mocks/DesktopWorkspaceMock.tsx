import { Bot, Check, ChevronRight, FilePen, Folder, Terminal } from 'lucide-react';
import { WORKSPACE_DIFF_ROWS, WORKSPACE_PROJECTS } from '../../content/mockData';

export function DesktopWorkspaceMock() {
  return (
    <div className="mock-shell mock-workspace" aria-label="mahcode desktop workspace preview">
      <aside className="mock-sidebar" aria-label="Projects and sessions">
        <div className="mock-sidebar__head">
          <span>Projects</span>
          <span>3</span>
        </div>

        {WORKSPACE_PROJECTS.map((project) => (
          <div key={project.name} className="mock-project">
            <div className="mock-project__name">
              <Folder size={13} aria-hidden="true" />
              <span>{project.name}</span>
            </div>
            {project.sessions.map((session) => (
              <div
                key={session.title}
                className={
                  session.active
                    ? 'mock-session-item mock-session-item--active'
                    : 'mock-session-item'
                }
              >
                <span className="mock-session-item__title">{session.title}</span>
                {session.running ? <span className="mock-dot mock-dot--accent" aria-hidden="true" /> : null}
              </div>
            ))}
          </div>
        ))}
      </aside>

      <div className="mock-main">
        <header className="mock-session-header">
          <div className="mock-session-header__left">
            <div className="mock-session-header__title">Tighten rate-limit middleware</div>
            <div className="mock-session-header__status">
              <span className="mock-dot mock-dot--accent" aria-hidden="true" />
              <span>Running 18s · 1 subagent</span>
            </div>
          </div>

          <div className="mock-session-header__meters">
            <span className="mock-chip mock-chip--accent">claude-code/opus</span>
            <span className="mock-chip">
              <span>Claude 68%</span>
              <span className="mock-quota-bar" aria-hidden="true">
                <span className="mock-quota-bar__fill" style={{ width: '68%' }} />
              </span>
            </span>
          </div>
        </header>

        <div className="mock-transcript">
          <div className="mock-user-msg">
            Tighten rate-limit middleware and verify auth integration tests.
          </div>

          <div className="mock-diff-card">
            <div className="mock-diff-card__head">
              <Check size={13} aria-hidden="true" />
              <FilePen size={13} aria-hidden="true" />
              <span className="mock-diff-card__verb">Edit</span>
              <span className="mock-diff-card__path">src/middleware/rate_limit.rs</span>
              <span className="mock-diff-stats">
                <span className="mock-diff-stats__add">+2</span>{' '}
                <span className="mock-diff-stats__del">−1</span>
              </span>
              <ChevronRight size={13} aria-hidden="true" />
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

          <div className="mock-quiet-row">
            <Check size={12} aria-hidden="true" />
            <Terminal size={12} aria-hidden="true" />
            <span>Ran</span>
            <span className="mock-quiet-row__cmd">cargo test --package api-gateway</span>
            <span className="mock-subagent-row__meta">4.2s</span>
          </div>

          <div className="mock-subagent-row">
            <Bot size={13} aria-hidden="true" />
            <span className="mock-subagent-row__name">Antigravity · audit-headers</span>
            <span className="mock-subagent-row__task">Checking edge cases across 3 routes</span>
            <span className="mock-subagent-row__meta">Working · 11s</span>
          </div>

          <div className="mock-activity-line">
            <div className="mock-activity-line__left">
              <span className="mock-dot mock-dot--accent" aria-hidden="true" />
              <span>Running integration suite…</span>
            </div>
            <span className="mock-subagent-row__meta">~18.4k tok</span>
          </div>
        </div>

        <div className="mock-composer">
          <span className="mock-composer__placeholder">Message or steer running turn…</span>
          <div className="mock-composer__tools">
            <span className="mock-chip">claude-code/opus</span>
            <span className="mock-chip">high</span>
          </div>
        </div>
      </div>
    </div>
  );
}
