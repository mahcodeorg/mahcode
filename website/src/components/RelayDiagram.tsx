import { ArrowDown, ArrowRight, ArrowLeft } from 'lucide-react';
import { RELAY_FACTS } from '../content/capabilities';

export function RelayDiagram() {
  return (
    <figure className="diagram-card" aria-label="Relay topology: daemons dial out over WSS to the relay, and clients connect over WSS with Noise IK end-to-end encryption">
      <div className="relay-diagram">
        <div className="relay-col">
          <div className="diagram-node">
            <span className="diagram-node__title">Home MacBook</span>
            <span className="diagram-node__sub">mahcode daemon</span>
          </div>
          <div className="diagram-node">
            <span className="diagram-node__title">Work laptop</span>
            <span className="diagram-node__sub">mahcode daemon</span>
          </div>
        </div>

        <div className="relay-edge" aria-hidden="true">
          <span className="relay-edge__label">WSS dial-out</span>
          <ArrowRight className="relay-arrow-h" size={16} />
          <ArrowDown className="relay-arrow-v" size={16} />
        </div>

        <div className="diagram-node diagram-node--hub">
          <span className="diagram-node__title">mahcode relay</span>
          <span className="diagram-node__sub">opaque Noise IK bytes</span>
        </div>

        <div className="relay-edge" aria-hidden="true">
          <span className="relay-edge__label">WSS</span>
          <ArrowLeft className="relay-arrow-h" size={16} />
          <ArrowDown className="relay-arrow-v" size={16} />
        </div>

        <div className="relay-col">
          <div className="diagram-node">
            <span className="diagram-node__title">iOS / Android</span>
            <span className="diagram-node__sub">Capacitor app</span>
          </div>
          <div className="diagram-node">
            <span className="diagram-node__title">Browser / macOS</span>
            <span className="diagram-node__sub">Web UI · thin app</span>
          </div>
        </div>
      </div>

      <ul className="diagram-facts">
        {RELAY_FACTS.map((fact) => (
          <li key={fact}>{fact}</li>
        ))}
      </ul>
    </figure>
  );
}
