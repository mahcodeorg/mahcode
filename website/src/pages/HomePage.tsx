import { Link } from 'react-router-dom';
import { CodeFrame } from '../components/CodeFrame';
import { TopologyDiagram } from '../components/TopologyDiagram';
import { AutomationsMock } from '../components/mocks/AutomationsMock';
import { DesktopWorkspaceMock } from '../components/mocks/DesktopWorkspaceMock';
import { EngineSwitchMock } from '../components/mocks/EngineSwitchMock';
import { PhoneRelayMock } from '../components/mocks/PhoneRelayMock';
import { DOWNLOAD_LINKS } from '../content/downloadLinks';
import {
  CONNECTED_SECTION,
  FOOTPRINT_SECTION,
  HARNESS_SECTION,
  HERO_CONTENT,
  INSTALL_STEPS,
  MCP_SECTION,
  SURFACES_SECTION,
} from '../content/siteContent';

export function HomePage() {
  return (
    <>
      <section className="hero">
        <div className="container">
          <div className="hero__intro reveal" style={{ '--i': 0 } as React.CSSProperties}>
            <h1 className="hero__title">
              {HERO_CONTENT.headlineLines.map((line, index) => (
                <span
                  key={line}
                  className={
                    index === HERO_CONTENT.headlineLines.length - 1
                      ? 'hero__title-line hero__title-line--accent'
                      : 'hero__title-line'
                  }
                >
                  {line}
                </span>
              ))}
            </h1>
            <p className="hero__lede">{HERO_CONTENT.lede}</p>
            <div className="hero__actions">
              <a className="btn btn--primary" href={HERO_CONTENT.primaryCta.href}>
                {HERO_CONTENT.primaryCta.label}
              </a>
              <a className="btn" href={HERO_CONTENT.secondaryCta.href}>
                {HERO_CONTENT.secondaryCta.label}
              </a>
            </div>
          </div>

          <div className="reveal" style={{ '--i': 1 } as React.CSSProperties}>
            <TopologyDiagram />
          </div>
        </div>
      </section>

      <section id="harness" className="band">
        <div className="container">
          <div className="diptych">
            <div className="diptych__copy">
              <p className="diptych__eyebrow">{HARNESS_SECTION.eyebrow}</p>
              <h2 className="diptych__title">{HARNESS_SECTION.title}</h2>
              <p className="diptych__body">{HARNESS_SECTION.body}</p>
              <ul className="diptych__points">
                {HARNESS_SECTION.points.map((point) => (
                  <li key={point} className="diptych__point">
                    <span className="diptych__bullet" aria-hidden="true" />
                    <span>{point}</span>
                  </li>
                ))}
              </ul>
            </div>

            <div className="diptych__visual">
              <EngineSwitchMock />
            </div>
          </div>

          <div className="harness-workspace">
            <DesktopWorkspaceMock />
          </div>
        </div>
      </section>

      <section id="mcp" className="band">
        <div className="container diptych diptych--reverse">
          <div className="diptych__copy">
            <p className="diptych__eyebrow">{MCP_SECTION.eyebrow}</p>
            <h2 className="diptych__title">{MCP_SECTION.title}</h2>
            <p className="diptych__body">{MCP_SECTION.body}</p>
            <ul className="diptych__points">
              {MCP_SECTION.points.map((point) => (
                <li key={point} className="diptych__point">
                  <span className="diptych__bullet" aria-hidden="true" />
                  <span>{point}</span>
                </li>
              ))}
            </ul>

            <div className="mcp-tools" aria-label="Selected MCP tools">
              {MCP_SECTION.tools.map((tool) => (
                <code key={tool} className="mcp-tool-chip">
                  {tool}
                </code>
              ))}
            </div>

            <div style={{ marginTop: 'var(--space-md)' }}>
              <CodeFrame
                label={MCP_SECTION.mcpSnippetLabel}
                status="JSON-RPC 2.0"
                code={MCP_SECTION.mcpSnippet}
              />
            </div>
          </div>

          <div className="diptych__visual">
            <AutomationsMock />
          </div>
        </div>
      </section>

      <section id="connected" className="band">
        <div className="container diptych">
          <div className="diptych__copy">
            <p className="diptych__eyebrow">{CONNECTED_SECTION.eyebrow}</p>
            <h2 className="diptych__title">{CONNECTED_SECTION.title}</h2>
            <p className="diptych__body">{CONNECTED_SECTION.body}</p>
            <ul className="diptych__points">
              {CONNECTED_SECTION.points.map((point) => (
                <li key={point} className="diptych__point">
                  <span className="diptych__bullet" aria-hidden="true" />
                  <span>{point}</span>
                </li>
              ))}
            </ul>
            <div className="hero__actions" style={{ marginTop: 'var(--space-md)' }}>
              <Link className="btn btn--primary" to="/install#phone">
                Connect your phone
              </Link>
              <Link className="btn" to="/install#relay">
                Deploy a relay
              </Link>
            </div>
          </div>

          <div className="diptych__visual">
            <PhoneRelayMock />
          </div>
        </div>
      </section>

      <section id="footprint" className="footprint-band">
        <div className="container">
          <div className="footprint-head">
            <h2 className="footprint-title">{FOOTPRINT_SECTION.title}</h2>
            <span className="footprint-sub">{FOOTPRINT_SECTION.subtitle}</span>
          </div>

          <div className="footprint-grid">
            {FOOTPRINT_SECTION.stats.map((stat) => (
              <div key={stat.label} className="footprint-stat">
                <span className="footprint-stat__value">{stat.value}</span>
                <p className="footprint-stat__label">{stat.label}</p>
              </div>
            ))}
          </div>

          <p className="footprint-footnote">{FOOTPRINT_SECTION.footnote}</p>
        </div>
      </section>

      <section id="install" className="band">
        <div className="container">
          <div className="install-grid">
            <div>
              <h2 className="diptych__title">{SURFACES_SECTION.title}</h2>
              <div className="surface-strip" style={{ marginTop: 'var(--space-md)', marginBottom: 0 }}>
                {SURFACES_SECTION.surfaces.map((surface) => (
                  <div key={surface.title} className="surface-cell">
                    <span className="surface-cell__tag">{surface.tag}</span>
                    <h3 className="surface-cell__title">{surface.title}</h3>
                    <p className="surface-cell__desc">{surface.desc}</p>
                  </div>
                ))}
              </div>
              <div className="hero__actions" style={{ marginTop: 'var(--space-md)' }}>
                <Link className="btn btn--primary" to="/install">
                  Install with your agent
                </Link>
                <Link className="btn" to="/download">
                  All downloads
                </Link>
                <a
                  className="btn"
                  href={DOWNLOAD_LINKS.agentRunbooksUrl}
                  target="_blank"
                  rel="noopener noreferrer"
                >
                  Agent runbooks
                </a>
              </div>
            </div>

            <div className="install-stack">
              {INSTALL_STEPS.map((step) => (
                <CodeFrame
                  key={step.label}
                  label={step.label}
                  status={step.status}
                  code={step.command}
                />
              ))}
            </div>
          </div>
        </div>
      </section>
    </>
  );
}
