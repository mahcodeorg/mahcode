import { Link } from 'react-router-dom';
import { CodeFrame } from '../components/CodeFrame';
import { WorkbenchTabs } from '../components/WorkbenchTabs';
import { RelayDiagram } from '../components/RelayDiagram';
import { ArchitectureDiagram } from '../components/ArchitectureDiagram';
import { HERO_DATA, MCP_SNIPPETS, MCP_TOOLS } from '../content/heroAndMcp';
import {
  AGENT_PROFILE_SNIPPET,
  CLIENT_SURFACES,
  EXTERNAL_ENGINES,
  HANDOFF_EXCERPT,
  NATIVE_HARNESS_FEATURES,
  PROVIDERS,
} from '../content/capabilities';
import {
  INSTALL_STEPS,
  WORKSPACE_CRATES,
} from '../content/architectureAndInstall';

export function HomePage() {
  return (
    <>
      <section className="hero">
        <div className="container hero__grid">
          <div>
            <p className="hero__eyebrow">{HERO_DATA.eyebrow}</p>
            <h1 className="hero__title">{HERO_DATA.headline}</h1>
            <p className="hero__lede">{HERO_DATA.lede}</p>
            <div className="hero__actions">
              <a className="btn btn--primary" href={HERO_DATA.primaryCta.href}>
                {HERO_DATA.primaryCta.label}
              </a>
              <a className="btn" href={HERO_DATA.secondaryCta.href}>
                {HERO_DATA.secondaryCta.label}
              </a>
            </div>
          </div>
          <CodeFrame
            label={HERO_DATA.codeLabel}
            status={HERO_DATA.codeStatus}
            code={HERO_DATA.codeSnippet}
          />
        </div>
      </section>

      <section id="mcp" className="band band--alt">
        <div className="container">
          <div className="section-head">
            <h2 className="section-head__title">MCP-first control plane</h2>
            <p className="section-head__lede">
              Expose mahcode as a JSON-RPC 2.0 MCP server over stdio or HTTP so Claude Code, Codex,
              or Antigravity can spawn and steer sessions — and consume project MCP servers with
              explicit trust.
            </p>
          </div>

          <div className="split-grid">
            <div className="ruled-list">
              {MCP_TOOLS.map((tool) => (
                <div key={tool.name} className="ruled-row">
                  <div>
                    <div className="ruled-row__name">{tool.name}</div>
                    <div className="ruled-row__meta">{tool.args}</div>
                  </div>
                  <p className="ruled-row__desc">{tool.summary}</p>
                </div>
              ))}
            </div>

            <div className="panel-grid" style={{ gridTemplateColumns: 'minmax(0, 1fr)' }}>
              <CodeFrame label=".mcp.json · local stdio" status="JSON-RPC 2.0" code={MCP_SNIPPETS.inbound} />
              <CodeFrame label="Remote MCP over relay" status="Noise IK" code={MCP_SNIPPETS.remote} />
              <CodeFrame label="Project MCP trust" code={MCP_SNIPPETS.trust} />
            </div>
          </div>
        </div>
      </section>

      <section id="engines" className="band">
        <div className="container">
          <div className="section-head">
            <h2 className="section-head__title">Run external agent engines inside one session model</h2>
            <p className="section-head__lede">
              Host Claude Code, Codex CLI, and Antigravity natively. Their tool calls render as
              native tool cards, subagents appear as live child sessions, and /handoff migrates
              context across engines.
            </p>
          </div>

          <div className="panel-grid panel-grid--three">
            {EXTERNAL_ENGINES.map((engine) => (
              <article key={engine.name} className="panel">
                <div className="panel__head">
                  <h3 className="panel__title">{engine.name}</h3>
                  <span className="panel__tag">{engine.cli}</span>
                </div>
                <p className="panel__body">{engine.detail}</p>
                <p className="panel__note">{engine.quotaNote}</p>
              </article>
            ))}
          </div>

          <div style={{ marginTop: 'var(--space-lg)' }}>
            <CodeFrame label="Cross-engine context migration" code={HANDOFF_EXCERPT} />
          </div>
        </div>
      </section>

      <section id="harness" className="band band--alt">
        <div className="container">
          <div className="section-head">
            <h2 className="section-head__title">Native Rust harness &amp; hierarchical subagents</h2>
            <p className="section-head__lede">
              Strict tool contracts, persistent background shell tracking, context compaction with
              checkpoints, and clean parent-to-child subagents — no peer-to-peer swarms.
            </p>
          </div>

          <div className="split-grid">
            <div className="panel-grid" style={{ gridTemplateColumns: 'minmax(0, 1fr)' }}>
              {NATIVE_HARNESS_FEATURES.map((feat) => (
                <article key={feat.title} className="panel">
                  <h3 className="panel__title">{feat.title}</h3>
                  <p className="panel__body">{feat.detail}</p>
                </article>
              ))}
            </div>
            <CodeFrame
              label=".mahcode/agents/rust-reviewer.md"
              status="YAML + Markdown"
              code={AGENT_PROFILE_SNIPPET}
            />
          </div>
        </div>
      </section>

      <section id="providers" className="band">
        <div className="container">
          <div className="section-head">
            <h2 className="section-head__title">Models &amp; providers</h2>
            <p className="section-head__lede">
              Direct streaming clients for major labs, ChatGPT subscription OAuth, and
              auto-discovered OpenAI-compatible gateways with reasoning-effort suffixes.
            </p>
          </div>

          <div className="table-wrap">
            <table className="data-table">
              <thead>
                <tr>
                  <th>Provider</th>
                  <th>Auth / Discovery</th>
                  <th>Capabilities</th>
                </tr>
              </thead>
              <tbody>
                {PROVIDERS.map((row) => (
                  <tr key={row.provider}>
                    <td><strong>{row.provider}</strong></td>
                    <td className="mono">{row.auth}</td>
                    <td>{row.capabilities}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </div>
      </section>

      <section id="clients" className="band band--alt">
        <div className="container">
          <div className="section-head">
            <h2 className="section-head__title">Clients everywhere, synced to one daemon</h2>
            <p className="section-head__lede">
              Run the daemon as a launchd LaunchAgent on macOS or a systemd user service on Linux.
              Attach from the Ratatui TUI, embedded Web UI, macOS app, or iOS and Android clients.
            </p>
          </div>

          <div className="panel-grid">
            {CLIENT_SURFACES.map((client) => (
              <article key={client.name} className="panel">
                <div className="panel__head">
                  <h3 className="panel__title">{client.name}</h3>
                  <span className="panel__tag">{client.stack}</span>
                </div>
                <p className="panel__body">{client.highlights}</p>
              </article>
            ))}
          </div>

          <div className="legal-callout">
            <span>
              <strong>iOS, Android &amp; macOS App Terms:</strong> Tokens stay in Keychain / Keystore;
              review the client license and data policy before installing.
            </span>
            <div className="legal-callout__links">
              <Link to="/eula">Read EULA</Link>
              <Link to="/privacy">Read Privacy Policy</Link>
            </div>
          </div>
        </div>
      </section>

      <section id="relay" className="band">
        <div className="container split-grid">
          <div>
            <div className="section-head" style={{ marginBottom: 'var(--space-md)' }}>
              <h2 className="section-head__title">Zero-port remote access relay</h2>
              <p className="section-head__lede">
                Each daemon dials out over WebSocket to your relay. Paired devices authenticate with
                Noise IK end-to-end encryption — the relay only forwards opaque bytes and can be
                revoked per device at any time.
              </p>
            </div>
            <p className="panel__body">
              Pair with <span className="mono">mc relay pair</span> (QR / <span className="mono">mahcode://pair</span>{' '}
              link + 6-digit confirmation code in an interactive TTY). Deployable via{' '}
              <span className="mono">helm/mahcode-relay</span> or standalone{' '}
              <span className="mono">mahcode relay-server</span>.
            </p>
          </div>
          <RelayDiagram />
        </div>
      </section>

      <section id="workbench" className="band band--alt">
        <div className="container">
          <div className="section-head">
            <h2 className="section-head__title">Automations, browser control &amp; hardening</h2>
            <p className="section-head__lede">
              Inspect the daemon’s scheduled prompts, optional Chrome CDP bridge, and layered
              credential protections.
            </p>
          </div>
          <WorkbenchTabs />
        </div>
      </section>

      <section id="architecture" className="band band--graphite">
        <div className="container">
          <div className="section-head">
            <h2 className="section-head__title">Balanced Rust 2024 workspace</h2>
            <p className="section-head__lede">
              Seven core crates plus an optional browser module — no micro-crate sprawl, no
              monolithic files, and strict separation of contracts, tools, providers, and UI.
            </p>
          </div>

          <div className="split-grid">
            <ArchitectureDiagram />
            <div className="crate-grid">
              {WORKSPACE_CRATES.map((crate) => (
                <div key={crate.name} className="crate-row">
                  <div className="crate-row__name">{crate.name}</div>
                  <div className="crate-row__role">{crate.role}</div>
                </div>
              ))}
            </div>
          </div>
        </div>
      </section>

      <section id="install" className="band">
        <div className="container">
          <div className="section-head">
            <h2 className="section-head__title">Get started</h2>
            <p className="section-head__lede">
              Requires Rust 1.85+ (2024 edition) and Node.js 20+ (optional, for embedding the Web UI)
              on macOS or Linux.
            </p>
          </div>

          <div className="panel-grid" style={{ gridTemplateColumns: 'minmax(0, 1fr)' }}>
            {INSTALL_STEPS.map((step) => (
              <CodeFrame key={step.label} label={step.label} code={step.command} />
            ))}
          </div>
        </div>
      </section>
    </>
  );
}
