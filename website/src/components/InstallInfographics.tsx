import { CalendarClock, Plug, Send, Sparkles } from 'lucide-react';
import { BotAvatar } from './BotAvatar';
import type { BotAvatarMood, BotSlug } from '../content/bots';
import { DOWNLOAD_LINKS } from '../content/downloadLinks';

export function HeroFlowGraphic() {
  const steps = [
    { icon: Sparkles, label: 'Copy prompt', sub: 'One click' },
    { icon: Send, label: 'Paste in your agent', sub: 'Any coding agent' },
    { icon: Plug, label: 'Agent installs', sub: 'Follows the runbook' },
    { icon: CalendarClock, label: 'Create a bot', sub: 'Start chatting', done: true },
  ];

  return (
    <div className="hero-flow" aria-label="Install workflow">
      {steps.map((step, idx) => {
        const Icon = step.icon;
        return (
          <div key={step.label} className="hero-flow__group">
            <div
              className={
                step.done
                  ? 'hero-flow__node hero-flow__node--done'
                  : 'hero-flow__node'
              }
            >
              <span className="hero-flow__icon" aria-hidden="true">
                <Icon size={16} />
              </span>
              <div className="hero-flow__text">
                <span className="hero-flow__label">{step.label}</span>
                <span className="hero-flow__sub">{step.sub}</span>
              </div>
            </div>
            {idx < steps.length - 1 ? (
              <span className="hero-flow__arrow" aria-hidden="true">
                <span className="hero-flow__dot" />
              </span>
            ) : null}
          </div>
        );
      })}
    </div>
  );
}

export function ConnectivityGraphic() {
  return (
    <div
      className="conn-diagram"
      aria-label="End-to-end encrypted connectivity from your machines through your relay to phone and Mac apps"
    >
      <div className="conn-diagram__header">
        <span className="conn-diagram__eyebrow">ZERO OPEN PORTS · NOISE IK E2E</span>
        <span className="conn-diagram__badge">
          <span>Noise_IK_25519_ChaChaPoly_BLAKE2s</span>
        </span>
      </div>

      <div className="conn-diagram__grid">
        <div className="conn-col">
          <div className="conn-node">
            <div>
              <div className="conn-node__title">Your machine(s)</div>
              <div className="conn-node__sub">Daemon + bots · Home Mac · Work Linux · Cloud pod</div>
            </div>
          </div>
          <div className="conn-col__meta">Outbound WSS tunnel · works behind NAT</div>
        </div>

        <div className="conn-link" aria-hidden="true">
          <svg className="conn-link__svg" viewBox="0 0 120 24" fill="none">
            <line x1="4" y1="12" x2="116" y2="12" className="conn-link__line" />
          </svg>
          <span className="conn-link__label">⇄ WSS</span>
        </div>

        <div className="conn-col conn-col--relay">
          <div className="conn-node conn-node--relay">
            <div>
              <div className="conn-node__title">
                <span className="conn-live-dot" aria-hidden="true" />
                Your Relay
              </div>
              <div className="conn-node__sub">VPS · Home server · Container host · k8s</div>
            </div>
          </div>
          <div className="conn-col__meta">Forwards opaque encrypted bytes only</div>
        </div>

        <div className="conn-link" aria-hidden="true">
          <svg className="conn-link__svg" viewBox="0 0 120 24" fill="none">
            <line x1="4" y1="12" x2="116" y2="12" className="conn-link__line" />
          </svg>
          <span className="conn-link__label">⇄ E2E</span>
        </div>

        <div className="conn-col">
          <div className="conn-node">
            <div>
              <div className="conn-node__title">Phone &amp; Mac apps</div>
              <div className="conn-node__sub">iPhone · Android · macOS</div>
            </div>
          </div>
          <div className="conn-col__meta">QR + 6-digit pairing · Keychain / Keystore</div>
        </div>
      </div>
    </div>
  );
}

export function JourneyStrip() {
  const items = [
    {
      href: '#daemon',
      num: '01',
      icon: Plug,
      title: 'Install daemon',
      status: 'CLI + TUI + Web UI',
    },
    {
      href: '#relay',
      num: '02',
      icon: CalendarClock,
      title: 'Deploy relay',
      status: 'VPS, home, cloud, or k8s',
    },
    {
      href: '#phone',
      num: '03',
      icon: Send,
      title: 'Connect devices',
      status: 'Android USB · iOS/Mac TestFlight',
    },
  ];

  return (
    <nav className="journey-strip" aria-label="Three-step install journey">
      {items.map((item) => {
        const Icon = item.icon;
        return (
          <a key={item.href} href={item.href} className="journey-card">
            <div className="journey-card__top">
              <span className="journey-card__num">{item.num}</span>
              <Icon size={16} className="journey-card__icon" aria-hidden="true" />
            </div>
            <div className="journey-card__title">{item.title}</div>
            <div className="journey-card__status">{item.status}</div>
          </a>
        );
      })}
    </nav>
  );
}

/** Tiny decorative bot strip reused on the download page. */
export function BotStrip({ bots }: { bots: { slug: BotSlug; mood: BotAvatarMood }[] }) {
  return (
    <div className="bot-strip" aria-hidden="true">
      {bots.map((b, i) => (
        <BotAvatar key={b.slug} slug={b.slug} size={30} mood={b.mood} delaySeconds={i * 0.4} />
      ))}
    </div>
  );
}

export const DOWNLOAD_REPO_URL = DOWNLOAD_LINKS.repoUrl;
