import { Link } from 'react-router-dom';
import {
  buildEulaSections,
  buildPrivacySections,
  LEGAL_CONFIG,
} from '../content/legalConfig';

interface LegalPageProps {
  kind: 'eula' | 'privacy';
}

export function LegalPage({ kind }: LegalPageProps) {
  const isEula = kind === 'eula';
  const title = isEula
    ? 'End User License Agreement (EULA)'
    : 'Privacy Policy';
  const sections = isEula
    ? buildEulaSections(LEGAL_CONFIG)
    : buildPrivacySections(LEGAL_CONFIG);

  return (
    <article className="legal-doc">
      <div className="container legal-doc__inner">
        <h1 className="legal-doc__title">{title}</h1>
        <p className="legal-doc__meta">
          Application: {LEGAL_CONFIG.appName} ({LEGAL_CONFIG.bundleId}) · Effective date:{' '}
          {LEGAL_CONFIG.effectiveDate} · Developer: {LEGAL_CONFIG.developerLegalName}
        </p>

        {sections.map((section) => (
          <section key={section.id} id={section.id} className="legal-doc__section">
            <h2>{section.heading}</h2>
            {section.paragraphs.map((text, idx) => (
              <p key={idx}>{text}</p>
            ))}
            {section.bullets ? (
              <ul>
                {section.bullets.map((bullet, idx) => (
                  <li key={idx}>{bullet}</li>
                ))}
              </ul>
            ) : null}
          </section>
        ))}

        <div className="legal-callout">
          <span>
            {isEula
              ? 'Review how the mobile and desktop apps handle tokens and relay traffic.'
              : 'Review the End User License Agreement for Apple App Store & desktop clients.'}
          </span>
          <div className="legal-callout__links">
            <Link to={isEula ? '/privacy' : '/eula'}>
              {isEula ? 'Privacy Policy' : 'End User License Agreement'}
            </Link>
            <Link to="/">Back to overview</Link>
          </div>
        </div>
      </div>
    </article>
  );
}
