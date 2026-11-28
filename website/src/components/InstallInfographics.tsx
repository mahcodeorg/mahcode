import {
  CheckCircle2,
  Copy,
  Cpu,
  Laptop,
  Lock,
  Radio,
  Server,
  Smartphone,
  Terminal,
} from 'lucide-react';

export function HeroFlowGraphic() {
  const steps = [
    { icon: Copy, label: 'Copy prompt', sub: 'One click' },
    { icon: Terminal, label: 'Paste in your agent', sub: 'Claude Code, Codex, mahcode…' },
    { icon: Cpu, label: 'Agent installs', sub: 'Follows the runbook' },
    { icon: CheckCircle2, label: 'Done', sub: 'Ready to code', done: true },
  ];

  return (
    <div className="hero-flow" aria-label="Agent-first install workflow">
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
          <Lock size={12} aria-hidden="true" />
          <span>Noise_IK_25519_ChaChaPoly_BLAKE2s</span>
        </span>
      </div>

      <div className="conn-diagram__grid">
        <div className="conn-col">
          <div className="conn-node">
            <Laptop size={16} className="conn-node__icon" aria-hidden="true" />
            <div>
              <div className="conn-node__title">Your machine(s)</div>
              <div className="conn-node__sub">Home Mac · Work Linux · Cloud pod</div>
            </div>
          </div>
          <div className="conn-col__meta">Outbound WSS tunnel · works behind NAT</div>
        </div>

        <div className="conn-link" aria-hidden="true">
          <svg className="conn-link__svg" viewBox="0 0 120 24" fill="none">
            <line
              x1="4"
              y1="12"
              x2="116"
              y2="12"
              className="conn-link__line"
            />
          </svg>
          <span className="conn-link__label">⇄ WSS</span>
        </div>

        <div className="conn-col conn-col--relay">
          <div className="conn-node conn-node--relay">
            <Server size={16} className="conn-node__icon" aria-hidden="true" />
            <div>
              <div className="conn-node__title">
                <span className="conn-live-dot" aria-hidden="true" />
                Your Relay
              </div>
              <div className="conn-node__sub">
                VPS · Home server · Container host · k8s
              </div>
            </div>
          </div>
          <div className="conn-col__meta">Forwards opaque encrypted bytes only</div>
        </div>

        <div className="conn-link" aria-hidden="true">
          <svg className="conn-link__svg" viewBox="0 0 120 24" fill="none">
            <line
              x1="4"
              y1="12"
              x2="116"
              y2="12"
              className="conn-link__line"
            />
          </svg>
          <span className="conn-link__label">⇄ E2E</span>
        </div>

        <div className="conn-col">
          <div className="conn-node">
            <Smartphone size={16} className="conn-node__icon" aria-hidden="true" />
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
      icon: Terminal,
      title: 'Install daemon',
      status: 'CLI + TUI + Web UI',
    },
    {
      href: '#relay',
      num: '02',
      icon: Radio,
      title: 'Deploy relay',
      status: 'VPS, home, cloud, or k8s',
    },
    {
      href: '#phone',
      num: '03',
      icon: Smartphone,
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
