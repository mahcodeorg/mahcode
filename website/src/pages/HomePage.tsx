import { useState } from 'react';
import { ArrowUpRight, ShieldCheck } from 'lucide-react';
import { Link } from 'react-router-dom';
import { BotAvatar } from '../components/BotAvatar';
import { BotCastStage } from '../components/BotCastStage';
import { CodeFrame } from '../components/CodeFrame';
import { TopologyDiagram } from '../components/TopologyDiagram';
import { AutomationsMock } from '../components/mocks/AutomationsMock';
import { BotWorkspaceMock } from '../components/mocks/BotWorkspaceMock';
import { McpControlMock } from '../components/mocks/McpControlMock';
import { PhoneRelayMock } from '../components/mocks/PhoneRelayMock';
import { DOWNLOAD_LINKS } from '../content/downloadLinks';
import {
  BOT_FEATURES_SECTION,
  CONNECTED_SECTION,
  FINAL_CTA,
  HERO_CONTENT,
  HOW_SECTION,
  INSTALL_TABS,
  MCP_SECTION,
  SURFACES_SECTION,
  TELEGRAM_SECTION,
  WORKFLOW_SECTION,
  WORKSPACE_SECTION,
} from '../content/siteContent';

const FEATURE_ICONS: Record<string, string> = {
  brain: '◆',
  scissors: '✂',
  zap: 'ϟ',
  calendar: '▦',
  messages: '⇄',
  telegram: '➤',
  plug: '⌁',
  shield: '⛨',
  worktree: '⎇',
};

const PARADE_BOTS: { slug: 'red-panda' | 'tabby-kitten' | 'mint-cube' | 'capybara' | 'arctic-fox' | 'teal-astronaut'; name: string }[] = [
  { slug: 'red-panda', name: 'Avatar artist' },
  { slug: 'tabby-kitten', name: 'Docs keeper' },
  { slug: 'mint-cube', name: 'Model auditor' },
  { slug: 'capybara', name: 'Field notes' },
  { slug: 'arctic-fox', name: 'Release scout' },
  { slug: 'teal-astronaut', name: 'Ops watch' },
];

export function HomePage() {
  const [activeMcpTool, setActiveMcpTool] = useState(MCP_SECTION.tools[0]!.name);
  const [activeMcpGroup, setActiveMcpGroup] = useState('All');
  const [activeInstallTab, setActiveInstallTab] = useState(INSTALL_TABS[0]!.id);

  const visibleMcpTools =
    activeMcpGroup === 'All'
      ? MCP_SECTION.tools
      : MCP_SECTION.tools.filter((t) => t.group === activeMcpGroup);
  const selectedMcpTool =
    visibleMcpTools.find((t) => t.name === activeMcpTool) ?? visibleMcpTools[0]!;
  const selectedInstallTab =
    INSTALL_TABS.find((t) => t.id === activeInstallTab) ?? INSTALL_TABS[0]!;

  return (
    <div className="site-glow">
      {/* 1 · Hero */}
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

            <div className="hero__engines-strip" aria-label="Project bot capabilities">
              {HERO_CONTENT.enginesStrip.map((label) => (
                <span key={label} className="hero__engine-pill">
                  {label}
                </span>
              ))}
            </div>
          </div>

          <div className="reveal" style={{ '--i': 1 } as React.CSSProperties}>
            <BotCastStage />
          </div>
        </div>

        <div className="container">
          <div className="avatar-parade" aria-label="A few of the animated bot avatars">
            {PARADE_BOTS.map((bot, i) => (
              <span key={bot.slug} className="avatar-parade__chip">
                <BotAvatar slug={bot.slug} size={26} mood="idle" delaySeconds={i * 0.6} />
                <span>{bot.name}</span>
              </span>
            ))}
            <span className="avatar-parade__chip">+ 31 more animated avatars</span>
          </div>
        </div>
      </section>

      {/* 2 · One bot per task */}
      <section id="bots" className="band">
        <div className="container">
          <div className="section-head">
            <p className="diptych__eyebrow">{BOT_FEATURES_SECTION.eyebrow}</p>
            <h2 className="diptych__title">{BOT_FEATURES_SECTION.title}</h2>
            <p className="diptych__body">{BOT_FEATURES_SECTION.body}</p>
          </div>

          <div className="bot-features-grid">
            {BOT_FEATURES_SECTION.features.map((feature) => (
              <article
                key={feature.id}
                className={
                  'wide' in feature && feature.wide
                    ? 'bot-feature-card bot-feature-card--wide'
                    : 'bot-feature-card'
                }
              >
                <span
                  className={
                    feature.tone === 'accent'
                      ? 'bot-feature-card__icon'
                      : feature.tone === 'violet'
                        ? 'bot-feature-card__icon bot-feature-card__icon--violet'
                        : feature.tone === 'ok'
                          ? 'bot-feature-card__icon bot-feature-card__icon--ok'
                          : 'bot-feature-card__icon bot-feature-card__icon--sky'
                  }
                  aria-hidden="true"
                >
                  {FEATURE_ICONS[feature.icon]}
                </span>
                <h3 className="bot-feature-card__title">{feature.title}</h3>
                <p className="bot-feature-card__body">{feature.body}</p>
                <span className="bot-feature-card__tag">
                  <code>{feature.tag}</code>
                </span>
              </article>
            ))}
          </div>

          <div className="engine-footnote">
            <span>
              <strong>Works with your existing CLI subscriptions behind the scenes</strong> — bring
              your own keys and engines, or use native Rust sessions.
            </span>
            <Link className="btn" to="/install">
              Install
            </Link>
          </div>
        </div>
      </section>

      {/* 3 · How a bot works */}
      <section id="how" className="band">
        <div className="container band-split band-split--narrow-copy">
          <div className="band-split__copy">
            <p className="diptych__eyebrow">{HOW_SECTION.eyebrow}</p>
            <h2 className="diptych__title">{HOW_SECTION.title}</h2>
            <p className="diptych__body">{HOW_SECTION.body}</p>
            <ol className="bot-steps">
              {HOW_SECTION.steps.map((step) => (
                <li key={step.title} className="bot-step">
                  <span>
                    <strong>{step.title}.</strong> {step.text}
                  </span>
                </li>
              ))}
            </ol>
          </div>

          <div className="band-split__visual">
            <div className="b2b-card">
              <div className="b2b-card__head">
                <span>Bots talking to bots</span>
                <span className="bot-status-pill bot-status-pill--violet">send_message</span>
              </div>
              <div className="b2b-card__body">
                <div className="b2b-hop">
                  <BotAvatar slug="arctic-fox" size={34} mood="thinking" statusTone="violet" />
                  <div>
                    <strong>Release Scout → Docs Keeper</strong>
                    <br />
                    Merged 14 PRs since Monday. Draft the release highlights from this table?
                    <span className="b2b-hop__meta">bot → bot · session message · 0 human clicks</span>
                  </div>
                </div>
                <div className="b2b-hop">
                  <BotAvatar slug="tabby-kitten" size={34} mood="happy" statusTone="ok" />
                  <div>
                    <strong>Docs Keeper → Release Scout</strong>
                    <br />
                    Done—grouped by user impact. I also updated Bot Context with the new flag names.
                    <span className="b2b-hop__meta">reply · worker spawned in isolated worktree</span>
                  </div>
                </div>
                <div className="b2b-hop">
                  <BotAvatar slug="shiba" size={34} mood="idle" statusTone="copper" />
                  <div>
                    <strong>Repo Maintainer</strong> woke up when the worker finished.
                    <span className="b2b-hop__meta">worker finished → bot wakes automatically</span>
                  </div>
                </div>
              </div>
            </div>
          </div>
        </div>
      </section>

      {/* 4 · Bot workspace preview */}
      <section id="workspace" className="band">
        <div className="container">
          <div className="section-head">
            <p className="diptych__eyebrow">{WORKSPACE_SECTION.eyebrow}</p>
            <h2 className="diptych__title">{WORKSPACE_SECTION.title}</h2>
            <p className="diptych__body">{WORKSPACE_SECTION.body}</p>
          </div>

          <div className="reveal" style={{ '--i': 0 } as React.CSSProperties}>
            <BotWorkspaceMock />
          </div>

          <ul className="diptych__points workspace-points">
            {WORKSPACE_SECTION.points.map((point) => (
              <li key={point} className="diptych__point">
                <span className="diptych__bullet" aria-hidden="true" />
                <span>{point}</span>
              </li>
            ))}
          </ul>
        </div>
      </section>

      {/* 5 · Telegram */}
      <section id="telegram" className="band">
        <div className="container band-split">
          <div className="band-split__copy">
            <p className="diptych__eyebrow">{TELEGRAM_SECTION.eyebrow}</p>
            <h2 className="diptych__title">{TELEGRAM_SECTION.title}</h2>
            <p className="diptych__body">{TELEGRAM_SECTION.body}</p>
            <ul className="diptych__points">
              {TELEGRAM_SECTION.points.map((point) => (
                <li key={point} className="diptych__point">
                  <span className="diptych__bullet" aria-hidden="true" />
                  <span>{point}</span>
                </li>
              ))}
            </ul>
            <div className="mcp-phase-pills">
              <span className="mcp-phase-pill">
                <code>send_telegram</code> ready
              </span>
              <span className="mcp-phase-pill mcp-phase-pill--violet">
                <code>swipe-reply</code> routing
              </span>
              <span className="mcp-phase-pill">
                Settings → Integrations → Telegram
              </span>
            </div>
          </div>

          <div className="band-split__visual">
            <div className="tg-card" role="img" aria-label="Telegram chat with a bot that sends updates and receives swipe replies">
              <div className="tg-card__head">
                <span className="tg-card__head-title">
                  <BotAvatar slug="shiba" size={30} mood="happy" statusTone="ok" />
                  <span>{TELEGRAM_SECTION.mock.botName}</span>
                </span>
                <span className="mcp-phase-pill">Telegram</span>
              </div>
              <div className="tg-card__body">
                {TELEGRAM_SECTION.mock.messages.map((m, i) =>
                  m.tone === 'out' ? (
                    <div key={i} className="tg-bubble tg-bubble--out">
                      <span className="tg-bubble__reply">{m.reply}</span>
                      {m.text}
                      <span className="tg-bubble__meta">{m.meta}</span>
                    </div>
                  ) : (
                    <div key={i} className="tg-bubble">
                      <span className="tg-bubble__sender">{m.sender}</span>
                      {m.text}
                      <span className="tg-bubble__meta">{m.meta}</span>
                    </div>
                  ),
                )}
              </div>
            </div>
          </div>
        </div>
      </section>

      {/* 6 · MCP-first */}
      <section id="mcp" className="band">
        <div className="container diptych">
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

            <div className="mcp-tools" role="group" aria-label="Filter MCP tools by group">
              {MCP_SECTION.toolGroups.map((group) => (
                <button
                  key={group}
                  type="button"
                  className={
                    activeMcpGroup === group
                      ? 'mcp-tool-chip mcp-tool-chip--active'
                      : 'mcp-tool-chip'
                  }
                  onClick={() => {
                    setActiveMcpGroup(group);
                    const next =
                      group === 'All'
                        ? MCP_SECTION.tools[0]!
                        : MCP_SECTION.tools.find((t) => t.group === group)!;
                    setActiveMcpTool(next.name);
                  }}
                >
                  {group}
                </button>
              ))}
            </div>

            <div className="mcp-tools" role="group" aria-label="Inspect MCP tools">
              {visibleMcpTools.map((tool) => (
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
          </div>

          <div className="diptych__visual">
            <McpControlMock />
          </div>
        </div>
      </section>

      {/* 7 · Hierarchical work */}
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

          <div className="workflow-automations diptych diptych--reverse">
            <div className="diptych__copy">
              <p className="diptych__eyebrow">{WORKFLOW_SECTION.automations.eyebrow}</p>
              <h3 className="workflow-automations__title">
                {WORKFLOW_SECTION.automations.title}
              </h3>
              <p className="diptych__body">{WORKFLOW_SECTION.automations.body}</p>
              <ul className="diptych__points">
                {WORKFLOW_SECTION.automations.points.map((point) => (
                  <li key={point} className="diptych__point">
                    <span className="diptych__bullet" aria-hidden="true" />
                    <span>{point}</span>
                  </li>
                ))}
              </ul>
            </div>

            <div className="diptych__visual">
              <AutomationsMock />
            </div>
          </div>
        </div>
      </section>

      {/* 8 · Remote relay */}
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
              <div
                className="hero__actions hero__actions--left"
                style={{ marginTop: 'var(--space-md)' }}
              >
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

      {/* 9 · Install & surfaces */}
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
              <div
                className="hero__actions hero__actions--left"
                style={{ marginTop: 'var(--space-md)' }}
              >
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

      {/* 10 · Final CTA */}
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
          <p className="cta-band__note">
            <ShieldCheck size={13} aria-hidden="true" /> Open source · MIT OR Apache-2.0 · Pure Rust
          </p>
        </div>
      </section>
    </div>
  );
}
