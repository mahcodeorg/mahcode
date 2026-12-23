import { useEffect, useState } from 'react';
import { Sparkles, Users } from 'lucide-react';
import { BotAvatar } from './BotAvatar';
import { HERO_BOT_CAST, type HeroBotCard } from '../content/bots';

function scenarioSummary(card: HeroBotCard): string {
  return card.workers;
}

export function BotCastStage() {
  const [activeId, setActiveId] = useState(HERO_BOT_CAST[0]!.id);
  const active = HERO_BOT_CAST.find((b) => b.id === activeId) ?? HERO_BOT_CAST[0]!;

  // Gently rotate the previewed bot so the hero feels alive.
  useEffect(() => {
    const reduce = window.matchMedia('(prefers-reduced-motion: reduce)').matches;
    if (reduce) return;
    const timer = window.setInterval(() => {
      setActiveId((prev) => {
        const idx = HERO_BOT_CAST.findIndex((b) => b.id === prev);
        return HERO_BOT_CAST[(idx + 1) % HERO_BOT_CAST.length]!.id;
      });
    }, 6500);
    return () => window.clearInterval(timer);
  }, []);

  return (
    <div className="bot-cast-stage" aria-label="A cast of dedicated mahcode bots, each with its own chat, context, and workers">
      <div className="bot-cast-stage__bar">
        <span className="bot-cast-stage__title">
          <Sparkles size={14} aria-hidden="true" />
          <span>One project · a whole cast of bots</span>
        </span>
        <span className="bot-cast-stage__meta">
          <span className="cast-legend">
            <span className="cast-legend__dot cast-legend__dot--ok">Active</span>
            <span className="cast-legend__dot cast-legend__dot--violet">Thinking</span>
            <span className="cast-legend__dot cast-legend__dot--copper">Needs OK</span>
            <span className="cast-legend__dot cast-legend__dot--muted">Idle</span>
          </span>
        </span>
      </div>

      <div className="bot-cast-stage__body">
        <div className="bot-cast-grid" role="listbox" aria-label="Pick a bot to preview its chat">
          {HERO_BOT_CAST.map((bot, i) => {
            const isActive = bot.id === activeId;
            return (
              <button
                key={bot.id}
                type="button"
                role="option"
                aria-selected={isActive}
                className={
                  isActive ? 'bot-cast-card bot-cast-card--active bot-avatar-host' : 'bot-cast-card bot-avatar-host'
                }
                onClick={() => setActiveId(bot.id)}
                onMouseEnter={() => setActiveId(bot.id)}
                onFocus={() => setActiveId(bot.id)}
              >
                <BotAvatar
                  slug={bot.avatar}
                  size={46}
                  mood={bot.mood}
                  delaySeconds={i * 0.45}
                  statusTone={bot.tone}
                />
                <span className="bot-cast-card__info">
                  <span className="bot-cast-card__top">
                    <span className="bot-cast-card__name">{bot.name}</span>
                    <span className={`bot-status-pill bot-status-pill--${bot.tone}`}>{bot.status}</span>
                  </span>
                  <span className="bot-cast-card__role">{bot.role}</span>
                  <span className="bot-cast-card__activity">{bot.activity}</span>
                </span>
              </button>
            );
          })}
        </div>

        <div className="bot-preview-pane" aria-live="polite">
          <div className="bot-preview-pane__head">
            <BotAvatar
              slug={active.avatar}
              size={44}
              mood={active.mood}
              statusTone={active.tone}
            />
            <div>
              <div className="bot-preview-pane__title">{active.name}</div>
              <div className="bot-preview-pane__sub">
                #{active.project} · {active.model}
              </div>
            </div>
          </div>

          <div className="bot-preview-pane__messages">
            {active.messages.map((m, i) => (
              <div key={`${active.id}-${i}`} className={`bot-msg bot-msg--${m.from}`}>
                {m.text}
                <span className="bot-msg__meta">{m.meta}</span>
              </div>
            ))}
          </div>

          <div className="bot-preview-pane__context">
            <div className="bot-preview-pane__context-head">
              <span>Bot Context · {active.contextUsed}</span>
              <span>{scenarioSummary(active)}</span>
            </div>
            {active.facts.map((fact) => (
              <div key={fact} className="bot-preview-pane__fact">
                {fact}
              </div>
            ))}
            <div className="bot-preview-pane__fact" style={{ color: 'var(--color-faint)' }}>
              {active.schedule ? `Schedule: ${active.schedule}` : 'No schedule — talks when you do'}
            </div>
          </div>
        </div>
      </div>

      <div className="sr-only">
        <Users aria-hidden="true" />
        A project can hold as many dedicated bots as you need.
      </div>
    </div>
  );
}
