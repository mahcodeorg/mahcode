import { Check, Lock, Send } from 'lucide-react';
import { BotAvatar } from '../BotAvatar';
import { PHONE_SESSIONS } from '../../content/mockData';

const PHONE_BOT_AVATAR: Record<string, 'shiba' | 'coral-cat' | 'arctic-fox'> = {
  'retry-backoff': 'shiba',
  'pr-triage': 'coral-cat',
  'release-notes': 'arctic-fox',
};

export function PhoneRelayMock() {
  return (
    <div className="mock-phone-wrap">
      <div className="mock-phone" aria-label="Mobile client connected over encrypted relay to Project Bots">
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
                <BotAvatar
                  slug={PHONE_BOT_AVATAR[s.name] ?? 'shiba'}
                  size={18}
                  mood={s.active ? 'happy' : 'idle'}
                />
                <span>{s.name}</span>
              </span>
            ))}
          </div>

          <div className="mock-user-msg">
            Retry patch is green — merge it and tell Docs Keeper?
          </div>

          <div className="mock-diff-card">
            <div className="mock-diff-card__head">
              <Check size={12} aria-hidden="true" />
              <span className="mock-diff-card__verb">Bot Context updated</span>
              <span className="mock-diff-card__path">retry.rs</span>
              <span className="mock-diff-stats">
                <span className="mock-diff-stats__add">+2 facts</span>
              </span>
            </div>
          </div>

          <div className="mock-quiet-row">
            <Check size={12} aria-hidden="true" />
            <span>Worker finished</span>
            <span className="mock-quiet-row__cmd">28 tests pass · bot woke up</span>
          </div>

          <div className="mock-composer" style={{ margin: 0 }}>
            <span className="mock-composer__placeholder">Reply from phone…</span>
            <span className="mock-chip">
              <Send size={10} aria-hidden="true" />
            </span>
          </div>
        </div>
      </div>
    </div>
  );
}
