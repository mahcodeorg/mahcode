import { useState } from 'react';
import { Monitor, Smartphone, Terminal } from 'lucide-react';
import { DesktopWorkspaceMock } from './mocks/DesktopWorkspaceMock';
import { PhoneRelayMock } from './mocks/PhoneRelayMock';
import { TuiWorkspaceMock } from './mocks/TuiWorkspaceMock';

type SurfaceTab = 'desktop' | 'tui' | 'phone';

const SURFACE_TABS: {
  id: SurfaceTab;
  label: string;
  meta: string;
  icon: typeof Monitor;
}[] = [
  { id: 'desktop', label: 'Web & macOS (~1.2 MB)', meta: 'Embedded SPA / Swift WKWebView', icon: Monitor },
  { id: 'tui', label: 'Ratatui TUI (mc)', meta: 'Syntect · Subagent drawers', icon: Terminal },
  { id: 'phone', label: 'Phone over Noise IK', meta: 'iOS & Android · zero open ports', icon: Smartphone },
];

export function HeroSurfaceShowcase() {
  const [active, setActive] = useState<SurfaceTab>('desktop');

  return (
    <div className="hero-stage">
      <div className="hero-stage__bar">
        <div className="hero-stage__tabs" role="tablist" aria-label="Preview mahcode surfaces">
          {SURFACE_TABS.map((tab) => {
            const Icon = tab.icon;
            return (
              <button
                key={tab.id}
                type="button"
                role="tab"
                aria-selected={active === tab.id}
                className={
                  active === tab.id
                    ? 'hero-stage__tab hero-stage__tab--active'
                    : 'hero-stage__tab'
                }
                onClick={() => setActive(tab.id)}
              >
                <Icon size={14} aria-hidden="true" />
                <span>{tab.label}</span>
              </button>
            );
          })}
        </div>
        <span className="hero-stage__hint">
          {SURFACE_TABS.find((t) => t.id === active)?.meta}
        </span>
      </div>

      <div className="hero-stage__body">
        {active === 'desktop' ? <DesktopWorkspaceMock /> : null}
        {active === 'tui' ? <TuiWorkspaceMock /> : null}
        {active === 'phone' ? (
          <div className="hero-stage__phone-wrap">
            <PhoneRelayMock />
          </div>
        ) : null}
      </div>
    </div>
  );
}
