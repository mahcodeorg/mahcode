import { Check, FilePen, Lock, Terminal } from 'lucide-react';
import { PHONE_SESSIONS } from '../../content/mockData';

export function PhoneRelayMock() {
  return (
    <div className="mock-phone-wrap">
      <div className="mock-phone" aria-label="Mobile client connected over encrypted relay">
        <div className="mock-phone__top">
          <div className="mock-phone__machine">
            <Lock size={13} aria-hidden="true" />
            <span>work-mac</span>
          </div>
          <span className="mock-chip mock-chip--accent">Noise IK</span>
        </div>

        <div className="mock-phone__body">
          <div className="mock-phone__sessions">
            {PHONE_SESSIONS.map((s) => (
              <span
                key={s.name}
                className={s.active ? 'mock-phone__pill mock-phone__pill--active' : 'mock-phone__pill'}
              >
                {s.name}
              </span>
            ))}
          </div>

          <div className="mock-user-msg">
            Check failing integration test and patch retry window.
          </div>

          <div className="mock-diff-card">
            <div className="mock-diff-card__head">
              <Check size={12} aria-hidden="true" />
              <FilePen size={12} aria-hidden="true" />
              <span className="mock-diff-card__verb">Edit</span>
              <span className="mock-diff-card__path">rate_limit.rs</span>
              <span className="mock-diff-stats">
                <span className="mock-diff-stats__add">+2</span>{' '}
                <span className="mock-diff-stats__del">−1</span>
              </span>
            </div>
          </div>

          <div className="mock-quiet-row">
            <Check size={12} aria-hidden="true" />
            <Terminal size={12} aria-hidden="true" />
            <span>Ran</span>
            <span className="mock-quiet-row__cmd">cargo test · 14 passed</span>
          </div>

          <div className="mock-composer" style={{ margin: 0 }}>
            <span className="mock-composer__placeholder">Reply from phone…</span>
            <span className="mock-chip">codex/gpt-5.5</span>
          </div>
        </div>
      </div>
    </div>
  );
}
