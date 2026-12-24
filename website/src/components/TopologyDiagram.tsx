import { Lock, Monitor, Server, Sparkles, Terminal, Workflow } from 'lucide-react';
import { BotAvatar } from './BotAvatar';
import { TOPOLOGY_BOTS, TOPOLOGY_PHONE_SESSIONS } from '../content/mockData';

function HorizontalConnector({
  variant,
  label,
}: {
  variant: 'converge' | 'dialout' | 'fanout';
  label: string;
}) {
  return (
    <div className="topo-conn topo-conn--h" aria-hidden="true">
      <svg
        className="topo-svg"
        viewBox="0 0 120 120"
        preserveAspectRatio="none"
        focusable="false"
      >
        {variant === 'converge' ? (
          <>
            <path className="topo-line" d="M 0 32 C 55 32, 65 60, 114 60" />
            <path className="topo-line" d="M 0 88 C 55 88, 65 60, 114 60" />
            <path className="topo-pulse" d="M 0 32 C 55 32, 65 60, 114 60" />
            <path className="topo-pulse topo-pulse--delay" d="M 0 88 C 55 88, 65 60, 114 60" />
            <polygon className="topo-arrow" points="118,60 110,56 110,64" />
          </>
        ) : null}

        {variant === 'dialout' ? (
          <>
            <path className="topo-line" d="M 118 60 L 6 60" />
            <path className="topo-pulse" d="M 118 60 L 6 60" />
            <polygon className="topo-arrow" points="2,60 10,56 10,64" />
          </>
        ) : null}

        {variant === 'fanout' ? (
          <>
            <path className="topo-line" d="M 4 60 C 55 60, 65 22, 120 22" />
            <path className="topo-line" d="M 4 60 L 120 60" />
            <path className="topo-line" d="M 4 60 C 55 60, 65 98, 120 98" />
            <path className="topo-pulse" d="M 4 60 C 55 60, 65 22, 120 22" />
            <path className="topo-pulse topo-pulse--delay" d="M 4 60 L 120 60" />
            <path className="topo-pulse" d="M 4 60 C 55 60, 65 98, 120 98" />
            <polygon className="topo-arrow" points="2,60 10,56 10,64" />
          </>
        ) : null}
      </svg>
      <span className="topo-conn__label">{label}</span>
    </div>
  );
}

function VerticalConnector({
  label,
  direction = 'down',
}: {
  label: string;
  direction?: 'down' | 'up';
}) {
  return (
    <div className="topo-conn topo-conn--v" aria-hidden="true">
      <svg className="topo-svg topo-svg--v" viewBox="0 0 24 44" focusable="false">
        {direction === 'down' ? (
          <>
            <path className="topo-line" d="M 12 2 L 12 38" />
            <path className="topo-pulse" d="M 12 2 L 12 38" />
            <polygon className="topo-arrow" points="12,42 8,34 16,34" />
          </>
        ) : (
          <>
            <path className="topo-line" d="M 12 42 L 12 6" />
            <path className="topo-pulse" d="M 12 42 L 12 6" />
            <polygon className="topo-arrow" points="12,2 8,10 16,10" />
          </>
        )}
      </svg>
      <span className="topo-conn__label">{label}</span>
    </div>
  );
}

function MiniPhoneNode({ label }: { label: 'iPhone app' | 'Android app' }) {
  return (
    <div className="topo-phone">
      <div className="topo-phone__head">
        <span className="topo-phone__title">{label}</span>
        <Lock size={11} aria-hidden="true" />
      </div>
      <div className="topo-phone__list">
        {TOPOLOGY_PHONE_SESSIONS.map((item) => (
          <div
            key={item.name}
            className={item.active ? 'topo-phone__row topo-phone__row--active' : 'topo-phone__row'}
          >
            <span className="topo-phone__dot" aria-hidden="true" />
            <span className="topo-phone__name">{item.name}</span>
          </div>
        ))}
      </div>
    </div>
  );
}

export function TopologyDiagram() {
  return (
    <figure className="topology">
      <div
        className="topology__canvas"
        role="img"
        aria-label="mahcode architecture: iPhone and Android apps connect over end-to-end encrypted WSS through your own Noise IK relay. Your daemon dials out with zero open ports, hosting Project Bots with their own Bot Context and worker sessions in isolated git worktrees, alongside local TUI, Web and macOS surfaces, and any MCP client on localhost."
      >
        {/* 1. Mobile clients */}
        <div className="topo-col topo-col--phones">
          <MiniPhoneNode label="iPhone app" />
          <MiniPhoneNode label="Android app" />
        </div>

        <HorizontalConnector variant="converge" label="E2E encrypted" />
        <VerticalConnector direction="down" label="WSS · end-to-end encrypted" />

        {/* 2. Relay */}
        <div className="topo-col topo-col--relay">
          <div className="topo-node topo-node--relay">
            <div className="topo-node__head">
              <Server size={14} aria-hidden="true" />
              <span className="topo-node__title">Relay</span>
            </div>
            <p className="topo-node__sub">Your cheap server</p>
            <span className="topo-badge">Noise IK · opaque bytes</span>
          </div>
        </div>

        <HorizontalConnector variant="dialout" label="dials out — zero open ports" />
        <VerticalConnector direction="up" label="dials out — zero open ports" />

        {/* 3. Daemon + bots (centerpiece) */}
        <div className="topo-col topo-col--daemon">
          <div className="topo-node topo-node--daemon">
            <div className="topo-daemon__top">
              <div>
                <span className="topo-daemon__kicker">Project Bots</span>
                <h2 className="topo-daemon__title">Daemon on your machine</h2>
              </div>
              <span className="topo-badge topo-badge--accent">Single Rust binary</span>
            </div>

            <div className="topo-engines">
              {TOPOLOGY_BOTS.map((bot, i) => (
                <span key={bot.name} className="topo-bot-chip">
                  <BotAvatar
                    slug={bot.slug}
                    size={20}
                    mood={bot.mood}
                    delaySeconds={i * 0.4}
                  />
                  <span>{bot.name}</span>
                </span>
              ))}
            </div>

            <p className="topo-daemon__meta">
              Bot Context · lossless compaction · worker worktrees · Telegram
            </p>
          </div>
        </div>

        <HorizontalConnector variant="fanout" label="localhost" />
        <VerticalConnector direction="up" label="localhost" />

        {/* 4. Local surfaces & MCP */}
        <div className="topo-col topo-col--local">
          <div className="topo-local-card topo-local-card--tui">
            <div className="topo-local-card__head">
              <Terminal size={13} aria-hidden="true" />
              <span>TUI</span>
            </div>
            <span className="topo-local-card__meta">mahcode · Terminal UI</span>
          </div>

          <div className="topo-local-card">
            <div className="topo-local-card__head">
              <Monitor size={13} aria-hidden="true" />
              <span>Web UI &amp; macOS</span>
            </div>
            <span className="topo-local-card__meta">Bot workspace · overview</span>
          </div>

          <div className="topo-local-card topo-local-card--mcp">
            <div className="topo-local-card__head">
              <Workflow size={13} aria-hidden="true" />
              <span>Any MCP client</span>
            </div>
            <span className="topo-local-card__meta">mahcode mcp serve · /api/mcp</span>
          </div>

          <div className="topo-local-card topo-local-card--telegram">
            <div className="topo-local-card__head">
              <Sparkles size={13} aria-hidden="true" />
              <span>Telegram</span>
            </div>
            <span className="topo-local-card__meta">send_telegram · swipe-reply</span>
          </div>
        </div>
      </div>

      <figcaption className="sr-only">
        Topology: iPhone and Android apps connect over end-to-end encrypted WebSockets (Noise IK)
        to your self-hosted relay, which forwards opaque bytes. The mahcode daemon on your machine
        dials out to the relay with zero open ports, hosting Project Bots with Bot Context, lossless
        split-tail compaction, and worker sessions in isolated git worktrees. Locally it serves the
        TUI, the Web UI, the macOS app, and any MCP client on localhost; bots reach you on Telegram.
      </figcaption>
    </figure>
  );
}
