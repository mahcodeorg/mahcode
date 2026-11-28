import { Link } from 'react-router-dom';
import { CodeFrame } from '../components/CodeFrame';
import { DOWNLOAD_LINKS } from '../content/downloadLinks';
import { MOBILE_STEPS } from '../content/pagesContent';

export function MobilePage() {
  return (
    <section className="subpage">
      <div className="container">
        <div className="subpage-head">
          <p className="diptych__eyebrow">MOBILE &amp; RELAY</p>
          <h1 className="subpage-head__title">Reach your daemon from your phone.</h1>
          <p className="subpage-head__lede">
            Phones never connect directly to your home or office NAT. Your mahcode daemon dials out
            over WebSocket to a tiny relay you host yourself, and all traffic between phone and
            daemon is end-to-end encrypted with Noise IK (
            <code>Noise_IK_25519_ChaChaPoly_BLAKE2s</code>).
          </p>
          <div className="subpage-head__actions">
            <a
              className="btn btn--primary"
              href={DOWNLOAD_LINKS.relayGuideUrl}
              target="_blank"
              rel="noopener noreferrer"
            >
              Full relay guide on GitHub
            </a>
            <Link className="btn" to="/build#android">
              Build Android app
            </Link>
          </div>
        </div>

        <div className="step-stack">
          <article className="step-card">
            <div className="step-card__head">
              <span className="step-card__num">Step 01 · Host &amp; Enroll</span>
            </div>
            <h2 className="step-card__title">Set up a relay and enroll your machine</h2>
            <p className="step-card__body">
              The relay is a single-replica service (~0.1 CPU / 64 MB) packaged in{' '}
              <code>helm/mahcode-relay/</code> using <code>{DOWNLOAD_LINKS.containerImage}</code>.
              Create an enrollment token secret, deploy the relay chart (or run{' '}
              <code>mahcode relay-server</code> behind a TLS reverse proxy), then register your
              daemon once with <code>mc relay connect</code>.
            </p>

            <div className="step-card__grid">
              <CodeFrame
                label={MOBILE_STEPS.deployRelayK8sLabel}
                status="Kubernetes"
                code={MOBILE_STEPS.deployRelayK8sCode}
              />
              <CodeFrame
                label={MOBILE_STEPS.deployRelayStandaloneLabel}
                status="Standalone"
                code={MOBILE_STEPS.deployRelayStandaloneCode}
              />
            </div>

            <CodeFrame
              label={MOBILE_STEPS.enrollMachineLabel}
              status="On your machine"
              code={MOBILE_STEPS.enrollMachineCode}
            />
          </article>

          <article className="step-card">
            <div className="step-card__head">
              <span className="step-card__num">Step 02 · Mobile Clients</span>
            </div>
            <h2 className="step-card__title">Install the phone app</h2>
            <p className="step-card__body">
              Both mobile apps store pairing keys and relay tokens in hardware-backed secure
              storage (iOS Keychain / Android Keystore) and never transmit plaintext credentials over
              the relay.
            </p>

            <div className="step-card__grid">
              <div className="download-card">
                <div className="download-card__top">
                  <span className="download-card__tag">iOS 15.5+ · iPhone</span>
                  <span
                    className={
                      DOWNLOAD_LINKS.iosTestFlightUrl
                        ? 'status-pill status-pill--ready'
                        : 'status-pill status-pill--soon'
                    }
                  >
                    {DOWNLOAD_LINKS.iosStatus}
                  </span>
                </div>
                <h3 className="download-card__title">iPhone App</h3>
                <p className="download-card__desc">
                  Distributed via TestFlight. Once the public invite link is live it will appear
                  here and on the Downloads page.
                </p>
                {DOWNLOAD_LINKS.iosTestFlightUrl ? (
                  <div className="download-card__actions">
                    <a
                      className="btn btn--primary"
                      href={DOWNLOAD_LINKS.iosTestFlightUrl}
                      target="_blank"
                      rel="noopener noreferrer"
                    >
                      Join TestFlight
                    </a>
                  </div>
                ) : null}
              </div>

              <div className="download-card">
                <div className="download-card__top">
                  <span className="download-card__tag">Android · Capacitor</span>
                  <span
                    className={
                      DOWNLOAD_LINKS.androidStoreUrl
                        ? 'status-pill status-pill--ready'
                        : 'status-pill status-pill--soon'
                    }
                  >
                    {DOWNLOAD_LINKS.androidStatus}
                  </span>
                </div>
                <h3 className="download-card__title">Android App</h3>
                <p className="download-card__desc">
                  Play Store release is coming soon. Today you can build the APK from source and
                  install it over USB in a couple of minutes.
                </p>
                <div className="download-card__actions">
                  <Link className="btn btn--primary" to="/build#android">
                    Build &amp; install over USB
                  </Link>
                </div>
              </div>
            </div>
          </article>

          <article className="step-card">
            <div className="step-card__head">
              <span className="step-card__num">Step 03 · Human-Confirmed Pairing</span>
            </div>
            <h2 className="step-card__title">Pair your phone with your daemon</h2>
            <p className="step-card__body">
              Run <code>mc relay pair</code> in an interactive terminal on the machine (it refuses
              to run inside scripts or agent subprocesses). Scan the QR code or open the{' '}
              <code>mahcode://pair</code> link in the app, check that the fingerprints match, and
              type the 6-digit code shown on your phone into the terminal.
            </p>

            <CodeFrame
              label={MOBILE_STEPS.pairPhoneLabel}
              status="Interactive TTY"
              code={MOBILE_STEPS.pairPhoneCode}
            />
          </article>
        </div>

        <div className="info-callout">
          <p className="info-callout__copy">
            Need troubleshooting steps, non-Kubernetes TLS proxy examples, or device revocation
            details? Read the complete relay guide in the repository.
          </p>
          <a
            className="btn"
            href={DOWNLOAD_LINKS.relayGuideUrl}
            target="_blank"
            rel="noopener noreferrer"
          >
            docs/guides/relay.md
          </a>
        </div>
      </div>
    </section>
  );
}
