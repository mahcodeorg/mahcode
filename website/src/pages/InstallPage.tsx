import { ArrowUpRight } from 'lucide-react';
import { Link } from 'react-router-dom';
import { BotAvatar } from '../components/BotAvatar';
import { CopyButton } from '../components/CopyButton';
import {
  ConnectivityGraphic,
  HeroFlowGraphic,
  JourneyStrip,
} from '../components/InstallInfographics';
import { DOWNLOAD_LINKS } from '../content/downloadLinks';
import { INSTALL_JOURNEY_STEPS } from '../content/pagesContent';

export function InstallPage() {
  return (
    <section className="subpage">
      <div className="container">
        <div className="subpage-head">
          <p className="diptych__eyebrow">INSTALL MAHCODE</p>
          <h1 className="subpage-head__title">
            Copy one prompt. Let your agent install it.
          </h1>
          <p className="subpage-head__lede">
            Paste a prompt into your coding agent, or run the one-line installer yourself. Your
            agent reads the official runbook, sets up the daemon, deploys your relay anywhere, and
            connects your devices—so you can start hiring bots right away.
          </p>
          <p className="install-bot-line">
            <BotAvatar slug="mint-cube" size={30} mood="happy" delaySeconds={0.2} />
            <span>
              Then run <code>mahcode</code>, create a Project Bot, and keep chatting.
            </span>
          </p>
          <div className="subpage-head__actions">
            <a className="btn btn--primary" href="#daemon">
              Start with Step 01
            </a>
            <Link className="btn" to="/download">
              Platform availability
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

        <HeroFlowGraphic />
        <ConnectivityGraphic />
        <JourneyStrip />

        <div className="step-stack">
          {INSTALL_JOURNEY_STEPS.map((step) => (
            <article key={step.id} id={step.id} className="step-card">
              <div className="step-card__head">
                <span className="step-card__num">{step.tag}</span>
              </div>
              <h2 className="step-card__title">{step.title}</h2>
              <p className="step-card__body">{step.subtitle}</p>

              <div className="prompt-box">
                <div className="prompt-box__head">
                  <span className="prompt-box__label">
                    Paste into your coding agent
                  </span>
                  <CopyButton
                    text={step.prompt}
                    label={`${step.title} agent prompt`}
                    className="btn btn--primary"
                    buttonText="Copy prompt"
                    copiedText="Copied"
                  />
                </div>
                <p className="prompt-box__text">{step.prompt}</p>
              </div>

              <a
                className="runbook-link"
                href={step.runbookUrl}
                target="_blank"
                rel="noopener noreferrer"
              >
                <span>{step.runbookLabel}</span>
                <ArrowUpRight size={13} aria-hidden="true" />
              </a>
            </article>
          ))}
        </div>
      </div>
    </section>
  );
}
