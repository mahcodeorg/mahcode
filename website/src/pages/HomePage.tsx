import { useState } from 'react';
import { ArrowUpRight, ShieldCheck } from 'lucide-react';
import { Link } from 'react-router-dom';
import { CodeFrame } from '../components/CodeFrame';
import { HeroSurfaceShowcase } from '../components/HeroSurfaceShowcase';
import { TopologyDiagram } from '../components/TopologyDiagram';
import { AutomationsMock } from '../components/mocks/AutomationsMock';
import { EngineSwitchMock } from '../components/mocks/EngineSwitchMock';
import { PhoneRelayMock } from '../components/mocks/PhoneRelayMock';
import { DOWNLOAD_LINKS } from '../content/downloadLinks';
import {
  CONNECTED_SECTION,
  ENGINES_SECTION,
  FINAL_CTA,
  FOOTPRINT_SECTION,
  HERO_CONTENT,
  INSTALL_TABS,
  MCP_SECTION,
  SURFACES_SECTION,
  WORKFLOW_SECTION,
} from '../content/siteContent';

export function HomePage() {
  const [activeMcpTab, setActiveMcpTab] = useState(MCP_SECTION.snippets[0]!.id);
  const [activeMcpTool, setActiveMcpTool] = useState(MCP_SECTION.tools[0]!.name);
  const [activeInstallTab, setActiveInstallTab] = useState(INSTALL_TABS[0]!.id);

  const selectedMcpSnippet =
    MCP_SECTION.snippets.find((s) => s.id === activeMcpTab) ?? MCP_SECTION.snippets[0]!;
  const selectedMcpTool =
    MCP_SECTION.tools.find((t) => t.name === activeMcpTool) ?? MCP_SECTION.tools[0]!;
  const selectedInstallTab =
    INSTALL_TABS.find((t) => t.id === activeInstallTab) ?? INSTALL_TABS[0]!;

  return (
    <>
      <section className="hero">
        <div className="hero__grid-bg" aria-hidden="true" />
        <div className="container hero__inner">
          <div className="hero__intro reveal" style={{ '--i': 0 } as React.CSSProperties}>
            <div className="hero__eyebrow">
              <span className="hero__eyebrow-dot" aria-hidden="true" />
              <span>{HERO_CONTENT.eyebrow}</span>
            </div>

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
              <Link className="btn btn--primary" to={HERO_CONTENT.primaryCta.to}>
                {HERO_CONTENT.primaryCta.label}
              </Link>
              <Link className="btn" to={HERO_CONTENT.secondaryCta.to}>
                {HERO_CONTENT.secondaryCta.label}
              </Link>
              <a
                className="hero__source-link"
                href={DOWNLOAD_LINKS.repoUrl}
                target="_blank"
                rel="noopener noreferrer"
              >
                <span>{HERO_CONTENT.repoCta.label}</span>
                <ArrowUpRight size={14} aria-hidden="true" />
              </a>
            </div>

            <div className="hero__engines-strip" aria-label="Supported engines and protocols">
              {HERO_CONTENT.enginesStrip.map((label) => (
                <span key={label} className="hero__engine-pill">
                  {label}
                </span>
              ))}
            </div>
          </div>

          <div className="reveal" style={{ '--i': 1 } as React.CSSProperties}>
            <HeroSurfaceShowcase />
          </div>
        </div>
      </section>

      <section id="engines" className="band">
        <div className="container">
          <div className="section-head">
            <p className="diptych__eyebrow">{ENGINES_SECTION.eyebrow}</p>
            <h2 className="diptych__title">{ENGINES_SECTION.title}</h2>
            <p className="diptych__body">{ENGINES_SECTION.body}</p>
          </div>

          <div className="engines-grid">
            {ENGINES_SECTION.engines.map((engine) => (
              <article key={engine.id} className="engine-cell">
                <div className="engine-cell__top">
                  <h3 className="engine-cell__name">{engine.name}</h3>
                  <span className="engine-cell__badge">{engine.badge}</span>
                </div>
                <code className="engine-cell__auth">{engine.auth}</code>
                <p className="engine-cell__detail">{engine.detail}</p>
              </article>
            ))}
          </div>

          <div className="engine-switch-band">
            <div>
              <p className="diptych__eyebrow">MID-THREAD MIGRATION</p>
              <h3 className="engine-switch-note__title">
                Switch engines mid-thread without losing the session.
              </h3>
              <p className="engine-switch-note__body">
                Move a live session between Claude Code, Codex CLI, Antigravity, or direct API
                models—either carrying full history as-is or compacting cleanly with{' '}
                <code>/handoff</code>.
              </p>
            </div>
            <EngineSwitchMock />
          </div>
        </div>
      </section>

      <section id="workflow" className="band">
        <div className="container">
          <div className="section-head">
            <p className="diptych__eyebrow">{WORKFLOW_SECTION.eyebrow}</p>
            <h2 className="diptych__title">{WORKFLOW_SECTION.title}</h2>
            <p className="diptych__body">{WORKFLOW_SECTION.body}</p>
          </div>

          <div className="workflow-grid">
            {WORKFLOW_SECTION.pillars.map((pillar) => (
              <article key={pillar.title} className="workflow-card">
                <span className="workflow-card__eyebrow">{pillar.eyebrow}</span>
                <h3 className="workflow-card__title">{pillar.title}</h3>
                <p className="workflow-card__body">{pillar.body}</p>
                <ul className="workflow-card__list">
                  {pillar.highlights.map((item) => (
                    <li key={item} className="workflow-card__item">
                      <span className="diptych__bullet" aria-hidden="true" />
                      <span>{item}</span>
                    </li>
                  ))}
                </ul>
                <code className="workflow-card__code">{pillar.codeTag}</code>
              </article>
            ))}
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

            <div className="mcp-tools" role="group" aria-label="Inspect MCP tools">
              {MCP_SECTION.tools.map((tool) => (
                <button
                  key={tool.name}
                  type="button"
                  className={
                    activeMcpTool === tool.name
                      ? 'mcp-tool-chip mcp-tool-chip--active'
                      : 'mcp-tool-chip'
                  }
                  onClick={() => setActiveMcpTool(tool.name)}
                >
                  {tool.name}
                </button>
              ))}
            </div>

            <div className="mcp-tool-detail">
              <code>{selectedMcpTool.name}</code>
              <span>{selectedMcpTool.summary}</span>
            </div>

            <div className="mcp-tabs" role="tablist" aria-label="MCP transport examples">
              {MCP_SECTION.snippets.map((snippet) => (
                <button
                  key={snippet.id}
                  type="button"
                  role="tab"
                  aria-selected={activeMcpTab === snippet.id}
                  className={
                    activeMcpTab === snippet.id ? 'mcp-tab mcp-tab--active' : 'mcp-tab'
                  }
                  onClick={() => setActiveMcpTab(snippet.id)}
                >
                  {snippet.id}
                </button>
              ))}
            </div>

            <CodeFrame
              label={selectedMcpSnippet.label}
              status={selectedMcpSnippet.status}
              code={selectedMcpSnippet.code}
            />
          </div>

          <div className="diptych__visual">
            <AutomationsMock />
          </div>
        </div>
      </section>

      <section id="connected" className="band">
        <div className="container">
          <div className="diptych" style={{ marginBottom: 'var(--space-lg)' }}>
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
              <div className="hero__actions hero__actions--left" style={{ marginTop: 'var(--space-md)' }}>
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

          <TopologyDiagram />

          <div className="relay-steps" aria-label="Relay pairing flow">
            {CONNECTED_SECTION.commands.map((item) => (
              <div key={item.step} className="relay-step">
                <span className="relay-step__label">{item.step}</span>
                <code className="relay-step__cmd">{item.cmd}</code>
              </div>
            ))}
          </div>
        </div>
      </section>

      <section id="footprint" className="footprint-band">
        <div className="container">
          <div className="footprint-head">
            <div>
              <p className="diptych__eyebrow">{FOOTPRINT_SECTION.eyebrow}</p>
              <h2 className="footprint-title">{FOOTPRINT_SECTION.title}</h2>
            </div>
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

          <div className="footprint-security">
            {FOOTPRINT_SECTION.securityPoints.map((point) => (
              <div key={point} className="footprint-security__item">
                <ShieldCheck size={16} style={{ color: 'var(--color-accent)', flexShrink: 0, marginTop: '2px' }} aria-hidden="true" />
                <span>{point}</span>
              </div>
            ))}
          </div>
        </div>
      </section>

      <section id="install" className="band">
        <div className="container">
          <div className="section-head">
            <p className="diptych__eyebrow">{SURFACES_SECTION.eyebrow}</p>
            <h2 className="diptych__title">{SURFACES_SECTION.title}</h2>
          </div>

          <div className="install-grid">
            <div>
              <div className="surface-strip">
                {SURFACES_SECTION.surfaces.map((surface) => (
                  <div key={surface.title} className="surface-cell">
                    <span className="surface-cell__tag">{surface.tag}</span>
                    <h3 className="surface-cell__title">{surface.title}</h3>
                    <p className="surface-cell__desc">{surface.desc}</p>
                  </div>
                ))}
              </div>
              <div className="hero__actions hero__actions--left" style={{ marginTop: 'var(--space-md)' }}>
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
              <div className="mcp-tabs" style={{ marginTop: 0 }} role="tablist" aria-label="Install method">
                {INSTALL_TABS.map((tab) => (
                  <button
                    key={tab.id}
                    type="button"
                    role="tab"
                    aria-selected={activeInstallTab === tab.id}
                    className={
                      activeInstallTab === tab.id ? 'mcp-tab mcp-tab--active' : 'mcp-tab'
                    }
                    onClick={() => setActiveInstallTab(tab.id)}
                  >
                    {tab.tabLabel}
                  </button>
                ))}
              </div>

              <CodeFrame
                label={selectedInstallTab.frameLabel}
                status={selectedInstallTab.status}
                code={selectedInstallTab.code}
              />
            </div>
          </div>
        </div>
      </section>

      <section className="cta-band">
        <div className="container">
          <h2 className="cta-band__title">{FINAL_CTA.title}</h2>
          <p className="cta-band__body">{FINAL_CTA.body}</p>
          <div className="hero__actions">
            <Link className="btn btn--primary" to="/install">
              Install mahcode
            </Link>
            <Link className="btn" to="/download">
              All downloads
            </Link>
            <a
              className="btn"
              href={DOWNLOAD_LINKS.repoUrl}
              target="_blank"
              rel="noopener noreferrer"
            >
              Browse source on GitHub
            </a>
          </div>
        </div>
      </section>
    </>
  );
}
