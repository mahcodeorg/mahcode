import { CodeFrame } from '../components/CodeFrame';
import { DesktopWorkspaceMock } from '../components/mocks/DesktopWorkspaceMock';
import { EngineSwitchMock } from '../components/mocks/EngineSwitchMock';
import { AutomationsMock } from '../components/mocks/AutomationsMock';
import { PhoneRelayMock } from '../components/mocks/PhoneRelayMock';
import {
  AUTOMATIONS_SECTION,
  ENGINES_SECTION,
  HERO_CONTENT,
  INSTALL_STEPS,
  MOBILE_SECTION,
  SURFACES_SECTION,
} from '../content/siteContent';

export function HomePage() {
  return (
    <>
      <section className="hero">
        <div className="container">
          <div className="hero__intro reveal" style={{ '--i': 0 } as React.CSSProperties}>
            <p className="hero__eyebrow">{HERO_CONTENT.eyebrow}</p>
            <h1 className="hero__title">{HERO_CONTENT.headline}</h1>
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
            <DesktopWorkspaceMock />
          </div>
        </div>
      </section>

      <section id="engines" className="band">
        <div className="container diptych">
          <div className="diptych__copy">
            <p className="diptych__eyebrow">{ENGINES_SECTION.eyebrow}</p>
            <h2 className="diptych__title">{ENGINES_SECTION.title}</h2>
            <p className="diptych__body">{ENGINES_SECTION.body}</p>
            <ul className="diptych__points">
              {ENGINES_SECTION.points.map((point) => (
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
      </section>

      <section id="automations" className="band">
        <div className="container diptych diptych--reverse">
          <div className="diptych__copy">
            <p className="diptych__eyebrow">{AUTOMATIONS_SECTION.eyebrow}</p>
            <h2 className="diptych__title">{AUTOMATIONS_SECTION.title}</h2>
            <p className="diptych__body">{AUTOMATIONS_SECTION.body}</p>
            <ul className="diptych__points">
              {AUTOMATIONS_SECTION.points.map((point) => (
                <li key={point} className="diptych__point">
                  <span className="diptych__bullet" aria-hidden="true" />
                  <span>{point}</span>
                </li>
              ))}
            </ul>
            <div style={{ marginTop: 'var(--space-md)' }}>
              <CodeFrame
                label={AUTOMATIONS_SECTION.mcpSnippetLabel}
                status="JSON-RPC 2.0"
                code={AUTOMATIONS_SECTION.mcpSnippet}
              />
            </div>
          </div>

          <div className="diptych__visual">
            <AutomationsMock />
          </div>
        </div>
      </section>

      <section id="mobile" className="band">
        <div className="container diptych">
          <div className="diptych__copy">
            <p className="diptych__eyebrow">{MOBILE_SECTION.eyebrow}</p>
            <h2 className="diptych__title">{MOBILE_SECTION.title}</h2>
            <p className="diptych__body">{MOBILE_SECTION.body}</p>
            <ul className="diptych__points">
              {MOBILE_SECTION.points.map((point) => (
                <li key={point} className="diptych__point">
                  <span className="diptych__bullet" aria-hidden="true" />
                  <span>{point}</span>
                </li>
              ))}
            </ul>
          </div>

          <div className="diptych__visual">
            <PhoneRelayMock />
          </div>
        </div>
      </section>

      <section id="install" className="band">
        <div className="container">
          <div className="install-grid">
            <div>
              <p className="diptych__eyebrow">{SURFACES_SECTION.eyebrow}</p>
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
