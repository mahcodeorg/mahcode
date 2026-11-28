import { Link } from 'react-router-dom';
import { CodeFrame } from '../components/CodeFrame';
import { DOWNLOAD_LINKS } from '../content/downloadLinks';
import { DOWNLOAD_CARDS, type DownloadCardItem } from '../content/pagesContent';

function CardAction({
  action,
  primary,
}: {
  action: DownloadCardItem['primaryAction'];
  primary?: boolean;
}) {
  const cls = primary ? 'btn btn--primary' : 'btn';
  if (action.to) {
    return (
      <Link className={cls} to={action.to}>
        {action.label}
      </Link>
    );
  }
  if (action.href === null) {
    return (
      <span className="btn btn--disabled" aria-disabled="true">
        {action.disabledLabel ?? action.label}
      </span>
    );
  }
  return (
    <a
      className={cls}
      href={action.href}
      target="_blank"
      rel="noopener noreferrer"
    >
      {action.label}
    </a>
  );
}

export function DownloadPage() {
  return (
    <section className="subpage">
      <div className="container">
        <div className="subpage-head">
          <p className="diptych__eyebrow">DOWNLOADS &amp; PACKAGES</p>
          <h1 className="subpage-head__title">Get mahcode</h1>
          <p className="subpage-head__lede">
            Install the daemon, deploy a relay anywhere, or connect your macOS, iPhone, and Android
            devices. Everything is open source under MIT OR Apache-2.0.
          </p>
          <div className="subpage-head__actions">
            <Link className="btn btn--primary" to="/install">
              Agent-first install
            </Link>
            <Link className="btn" to="/install#relay">
              Deploy a relay
            </Link>
            <a
              className="btn"
              href={DOWNLOAD_LINKS.repoUrl}
              target="_blank"
              rel="noopener noreferrer"
            >
              GitHub Repo
            </a>
          </div>
        </div>

        <div className="download-grid">
          {DOWNLOAD_CARDS.map((card) => (
            <article
              key={card.id}
              className={
                card.id === 'docker' ? 'download-card download-card--wide' : 'download-card'
              }
            >
              <div className="download-card__top">
                <span className="download-card__tag">{card.tag}</span>
                <span
                  className={
                    card.statusTone === 'ready'
                      ? 'status-pill status-pill--ready'
                      : 'status-pill status-pill--soon'
                  }
                >
                  {card.status}
                </span>
              </div>

              <h2 className="download-card__title">{card.title}</h2>
              <p className="download-card__desc">{card.description}</p>

              {card.command ? (
                <CodeFrame
                  label={card.commandLabel ?? card.title}
                  code={card.command}
                />
              ) : null}

              <div className="download-card__actions">
                <CardAction action={card.primaryAction} primary />
                {card.secondaryAction ? (
                  <CardAction action={card.secondaryAction} />
                ) : null}
              </div>
            </article>
          ))}
        </div>
      </div>
    </section>
  );
}
