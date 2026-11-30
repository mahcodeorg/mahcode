import { Lock, Monitor, Server, Terminal, Workflow } from 'lucide-react';
import { TOPOLOGY_ENGINES, TOPOLOGY_PHONE_SESSIONS } from '../content/mockData';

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
        aria-label="mahcode architecture: iPhone and Android apps connect over end-to-end encrypted WSS through your own Noise IK relay. Your PC daemon dials out with no open ports, running Claude Code, Codex, Antigravity, and the native Rust agent in one harness, alongside local TUI, Web/macOS GUI, and any agent over MCP on localhost."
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

        <HorizontalConnector variant="dialout" label="dials out — no open ports" />
        <VerticalConnector direction="up" label="dials out — no open ports" />

        {/* 3. PC Daemon (centerpiece) */}
        <div className="topo-col topo-col--daemon">
          <div className="topo-node topo-node--daemon">
            <div className="topo-daemon__top">
              <div>
                <span className="topo-daemon__kicker">One harness</span>
                <h2 className="topo-daemon__title">Daemon on your PC</h2>
              </div>
              <span className="topo-badge topo-badge--accent">Single Rust binary</span>
            </div>

            <div className="topo-engines">
              {TOPOLOGY_ENGINES.map((engine) => (
                <span key={engine} className="topo-engine-chip">
                  {engine}
                </span>
              ))}
            </div>

            <p className="topo-daemon__meta">
              Same sessions · tool cards · subagents · switch mid-thread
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
            <span className="topo-local-card__meta">mc · Terminal UI</span>
          </div>

          <div className="topo-local-card">
            <div className="topo-local-card__head">
              <Monitor size={13} aria-hidden="true" />
              <span>GUI</span>
            </div>
            <span className="topo-local-card__meta">Web UI · macOS</span>
          </div>

          <div className="topo-local-card topo-local-card--mcp">
            <div className="topo-local-card__head">
              <Workflow size={13} aria-hidden="true" />
              <span>Any agent via MCP</span>
            </div>
            <span className="topo-local-card__meta">mc mcp serve · /api/mcp</span>
          </div>
        </div>
      </div>

      <figcaption className="sr-only">
        Topology: iPhone and Android apps connect over end-to-end encrypted WebSockets (Noise IK)
        to your self-hosted relay, which forwards opaque bytes. The mahcode daemon on your PC dials
        out to the relay with no open ports, unifying Claude Code, Codex, Antigravity, and the
        native Rust agent in one harness, while serving the local TUI, Web/macOS GUI, and any
        external agent over MCP on localhost.
      </figcaption>
    </figure>
  );
}
