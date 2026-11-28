import { Link } from 'react-router-dom';
import { CodeFrame } from '../components/CodeFrame';
import { CopyButton } from '../components/CopyButton';
import { DOWNLOAD_LINKS } from '../content/downloadLinks';
import { BUILD_ITEMS } from '../content/pagesContent';

export function BuildPage() {
  return (
    <section className="subpage">
      <div className="container">
        <div className="subpage-head">
          <p className="diptych__eyebrow">AGENT-FIRST BUILD</p>
          <h1 className="subpage-head__title">Let your agent build it.</h1>
          <p className="subpage-head__lede">
            Paste one of these prompts into your coding agent (mahcode, Claude Code, Codex, or any
            terminal agent) to clone the repository, build the target, and install it—or run the
            exact manual commands below yourself.
          </p>
          <div className="subpage-head__actions">
            <Link className="btn" to="/download">
              All downloads
            </Link>
            <Link className="btn" to="/mobile">
              Mobile &amp; relay setup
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

        <div className="step-stack">
          {BUILD_ITEMS.map((item) => (
            <article key={item.id} id={item.id} className="step-card">
              <div className="step-card__head">
                <span className="step-card__num">{item.tag}</span>
              </div>
              <h2 className="step-card__title">{item.title}</h2>
              <p className="step-card__body">{item.summary}</p>

              <div className="prompt-box">
                <div className="prompt-box__head">
                  <span className="prompt-box__label">
                    Prompt for your coding agent
                  </span>
                  <CopyButton
                    text={item.prompt}
                    label={`${item.title} agent prompt`}
                  />
                </div>
                <p className="prompt-box__text">{item.prompt}</p>
              </div>

              <CodeFrame
                label={item.manualLabel}
                status={item.manualStatus}
                code={item.manualCode}
              />
            </article>
          ))}
        </div>
      </div>
    </section>
  );
}
