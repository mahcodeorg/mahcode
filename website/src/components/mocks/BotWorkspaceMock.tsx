import {
  CalendarClock,
  CheckCircle2,
  FolderGit2,
  Plug,
  Send,
  ShieldCheck,
  Sparkles,
  Terminal,
  Zap,
} from 'lucide-react';
import { BotAvatar } from '../BotAvatar';
import { WORKSPACE_SIDEBAR_BOTS } from '../../content/bots';

const WORKSPACE_SESSIONS = [
  { name: 'retry-backoff', tone: 'ok' as const, model: 'worker · worktree' },
  { name: 'release-notes draft', tone: 'violet' as const, model: 'worker · worktree' },
];

export function BotWorkspaceMock() {
  const active = WORKSPACE_SIDEBAR_BOTS[0]!;

  return (
    <div className="bot-ws" role="img" aria-label="mahcode bot workspace: a project sidebar of dedicated bots, the selected bot's overview with Bot Context, schedules, managed sessions, and lossless split-tail compaction">
      <div className="bot-ws__chrome">
        <div className="bot-ws__tabs">
          <span className="bot-ws__tab bot-ws__tab--active">
            <FolderGit2 size={12} aria-hidden="true" />
            <span>acme-api</span>
          </span>
          <span className="bot-ws__tab">trading</span>
          <span className="bot-ws__tab">design-lab</span>
        </div>
        <span className="bot-ws__chrome-meta">
          <span className="bot-ws__chip bot-ws__chip--accent">Bots overview</span>
        </span>
      </div>

      <div className="bot-ws__layout">
        {/* Sidebar */}
        <aside className="bot-ws__sidebar" aria-hidden="true">
          <div className="bot-ws__section-label">
            <span>Bots · acme-api</span>
            <span>5</span>
          </div>

          {WORKSPACE_SIDEBAR_BOTS.map((bot, i) => (
            <div
              key={bot.id}
              className={
                bot.active ? 'bot-ws__bot-row bot-ws__bot-row--active' : 'bot-ws__bot-row'
              }
            >
              <BotAvatar
                slug={bot.avatar}
                size={32}
                mood={bot.mood}
                delaySeconds={i * 0.5}
                statusTone={bot.statusTone}
              />
              <div className="bot-ws__bot-row-info">
                <div className="bot-ws__bot-row-name">
                  <span>{bot.name}</span>
                  <span className={`bot-status-pill bot-status-pill--${bot.statusTone}`}>
                    {bot.statusText}
                  </span>
                </div>
                <div className="bot-ws__bot-row-sub">{bot.subtitle}</div>
                <div className="bot-ws__bot-row-meta">
                  ctx {bot.contextPct} · {bot.meta}
                </div>
              </div>
            </div>
          ))}

          <div className="bot-ws__section-label" style={{ marginTop: '0.35rem' }}>
            <span>Managed sessions</span>
          </div>
          {WORKSPACE_SESSIONS.map((s) => (
            <div key={s.name} className="bot-ws__session-row">
              <span className={`bot-ws__session-dot bot-ws__session-dot--${s.tone}`} />
              <span>{s.name}</span>
            </div>
          ))}
        </aside>

        {/* Main pane */}
        <div className="bot-ws__main" aria-hidden="true">
          <div className="bot-ws__hero">
            <div className="bot-ws__hero-avatar">
              <BotAvatar
                slug={active.avatar}
                size={64}
                mood="happy"
                statusTone="ok"
              />
            </div>
            <div className="bot-ws__hero-name">{active.name}</div>
            <div className="bot-ws__hero-sub">
              Persistent chat for PR triage. Wakes up whenever a worker finishes, keeps its own
              context, and pings you on Telegram when a decision is needed.
            </div>
            <div className="bot-ws__hero-chips">
              <span className="bot-ws__chip">
                <Sparkles size={11} aria-hidden="true" />
                deepseek-v4.1-flash
              </span>
              <span className="bot-ws__chip bot-ws__chip--violet">
                <ShieldCheck size={11} aria-hidden="true" />
                Bot Context 42k / 300k
              </span>
              <span className="bot-ws__chip bot-ws__chip--accent">
                <Zap size={11} aria-hidden="true" />
                <span className="bot-ws__compact-btn">Compact now</span>
              </span>
            </div>
          </div>

          <div className="bot-ws__cards-3">
            <div className="bot-ws__mini-card">
              <div className="bot-ws__mini-title">
                <CalendarClock size={12} aria-hidden="true" />
                <span>Schedules</span>
              </div>
              <div className="bot-ws__mini-text">
                Daily 09:00 · PR triage sweep
                <br />
                Weekdays 18:00 · release notes
              </div>
            </div>
            <div className="bot-ws__mini-card">
              <div className="bot-ws__mini-title">
                <Terminal size={12} aria-hidden="true" />
                <span>Managed sessions</span>
              </div>
              <div className="bot-ws__mini-text">
                retry-backoff · worker in isolated worktree
                <br />
                release-notes draft · worker in isolated worktree
              </div>
            </div>
            <div className="bot-ws__mini-card">
              <div className="bot-ws__mini-title">
                <Plug size={12} aria-hidden="true" />
                <span>MCP servers</span>
              </div>
              <div className="bot-ws__mini-text">
                mahcode · connected
                <br />
                docs index · connected
              </div>
            </div>
          </div>

          <div className="bot-ws__cards-2">
            <div className="bot-ws__meter-card">
              <div className="bot-ws__meter-head">
                <span>Last worker runs</span>
                <span>2 finished</span>
              </div>
              <div className="bot-ws__timeline">
                <div className="bot-ws__timeline-step bot-ws__timeline-step--done bot-ws__timeline-step--after">
                  <span className="bot-ws__timeline-dot" />
                  spawn
                </div>
                <div className="bot-ws__timeline-step bot-ws__timeline-step--done bot-ws__timeline-step--ok">
                  <span className="bot-ws__timeline-dot" />
                  worktree
                </div>
                <div className="bot-ws__timeline-step bot-ws__timeline-step--done">
                  <span className="bot-ws__timeline-dot" />
                  tests
                </div>
                <div className="bot-ws__timeline-step bot-ws__timeline-step--accent">
                  <span className="bot-ws__timeline-dot" />
                  wake bot
                </div>
              </div>
              <div className="bot-ws__bar-track">
                <div className="bot-ws__bar-fill" />
              </div>
              <div className="bot-ws__plan-list">
                <div className="bot-ws__plan-row">
                  <CheckCircle2 size={12} aria-hidden="true" />
                  <span>retry-backoff: 28 tests pass</span>
                </div>
                <div className="bot-ws__plan-row">
                  <CheckCircle2 size={12} aria-hidden="true" />
                  <span>Bot wakes up · context updated · Telegram sent</span>
                </div>
              </div>
            </div>

            <div className="bot-ws__meter-card bot-ws__meter-card--accent">
              <div className="bot-ws__meter-head">
                <span>Lossless split-tail compaction</span>
                <span>auto</span>
              </div>
              <div className="bot-ws__compact-meta">
                <span>
                  Mode <b>Lossless split-tail</b>
                </span>
                <span>
                  Keep last <b>3 turns</b> verbatim
                </span>
                <span>
                  Threshold <b>300k</b> tokens
                </span>
                <span>
                  Bot Context refresh <b>in background · ~40 quiet minutes</b>
                </span>
              </div>
            </div>
          </div>

          <div className="bot-ws__composer">
            <span>Keep chatting with {active.name} — it already remembers…</span>
            <span className="bot-ws__send">
              <Send size={13} aria-hidden="true" />
            </span>
          </div>
        </div>

        {/* Right overview pane */}
        <aside className="bot-ws__overview" aria-hidden="true">
          <div className="bot-ws__ov-card">
            <div className="bot-ws__ov-title">
              <span>Bot Context</span>
              <span>page 1 of 1</span>
            </div>
            <div className="bot-ws__fact">Retry backoff ceiling is 4s in src/http/retry.rs</div>
            <div className="bot-ws__fact">Always spawn code changes in workspace: &quot;new&quot;</div>
            <div className="bot-ws__fact">Reply on Telegram for merge approvals</div>
          </div>

          <div className="bot-ws__ov-card">
            <div className="bot-ws__ov-title">
              <span>Connected MCP</span>
              <span>2</span>
            </div>
            <div className="bot-ws__ov-row">
              <span>mahcode (self)</span>
              <span className="bot-ws__ov-ok">online</span>
            </div>
            <div className="bot-ws__ov-row">
              <span>docs index</span>
              <span className="bot-ws__ov-ok">online</span>
            </div>
          </div>

          <div className="bot-ws__ov-card bot-ws__ov-card--context">
            <div className="bot-ws__ov-title">
              <span>Last compaction</span>
              <span>12m ago</span>
            </div>
            <div className="bot-ws__compact-meta">
              <span>
                <b>Lossless split-tail</b> · kept 3 turns
              </span>
              <span>
                Older turns → <b>Bot Context</b>
              </span>
            </div>
          </div>

        </aside>
      </div>
    </div>
  );
}
