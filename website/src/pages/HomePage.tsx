import type { CSSProperties } from 'react';
import { Link } from 'react-router-dom';
import compactPoster from '../assets/app/compact-poster.webp';
import compactVideo from '../assets/app/compact.mp4';
import factsPoster from '../assets/app/facts-poster.webp';
import factsVideo from '../assets/app/facts.mp4';
import heroPoster from '../assets/app/hero-poster.webp';
import heroVideo from '../assets/app/hero.mp4';
import phone from '../assets/app/phone.webp';
import workersPoster from '../assets/app/workers-poster.webp';
import workersVideo from '../assets/app/workers.mp4';
import { AppClip } from '../components/AppClip';
import { BotAvatar } from '../components/BotAvatar';
import { CopyText } from '../components/CopyText';
import { frameStyle } from '../components/framing';
import { BOT_GALLERY, PERCHED_BOTS } from '../content/bots';
import { AGENT_PROMPTS, INSTALL_COMMAND } from '../content/downloadLinks';

const ALSO_INCLUDED = [
  ['Schedules', 'Run a bot every morning, every hour or just once.'],
  ['Teams of bots', 'Add as many as you like. They can message each other.'],
  ['MCP', 'Any MCP client can start sessions, send messages and read logs.'],
  ['Terminal', 'A full terminal app, if you prefer to stay there.'],
  ['Your browser', 'Build it from source and bots can also work in your own Chrome.'],
  ['Open source', 'MIT or Apache 2.0, written in Rust.'],
] as const;

export function HomePage() {
  return (
    <div className="container">
      <section className="hero">
        <h1>Coding bots that don't lose the thread.</h1>
        <p>
          Give each job its own bot and keep one chat going for as long as the job lasts. mahcode
          runs on your own computer and works with the Claude Code, Codex or Antigravity login you
          already have, or with API keys.
        </p>
        <div className="hero__install">
          <CopyText text={INSTALL_COMMAND} command />
          <Link to="/install">Other ways to install</Link>
        </div>
        <div className="stage">
          <AppClip
            src={heroVideo}
            poster={heroPoster}
            ratio="16 / 10"
            narrow={{ ratio: '4 / 5', position: '52% 50%' }}
            alt="The mahcode app: a bot takes a bug report, hands the fix to a worker and reports back."
          />
          <div className="perch">
            {PERCHED_BOTS.map((bot, i) => (
              <BotAvatar
                key={bot.name}
                bot={bot}
                delaySeconds={i * 1.3}
                style={{ '--sink': bot.sink } as CSSProperties}
              />
            ))}
          </div>
        </div>
      </section>

      <section className="split">
        <div>
          <h2>Long chats stay usable</h2>
          <p>
            When a chat gets too long, the bot summarizes the older part and keeps your latest
            messages word for word. Nothing is deleted. You can still scroll back to the first
            message.
          </p>
        </div>
        <AppClip
          src={compactVideo}
          poster={compactPoster}
          ratio="4 / 3"
          narrow={{ ratio: '16 / 15', position: '0% 50%' }}
          alt="A bot compacting its chat while the summary is being written."
        />
      </section>

      <section className="split">
        <div>
          <h2>It writes down what matters</h2>
          <p>
            Decisions, preferences and open questions go on a page that the bot keeps up to date by
            itself. You can read it, edit it, pin things and undo changes.
          </p>
        </div>
        <AppClip
          src={factsVideo}
          poster={factsPoster}
          ratio="4 / 3"
          narrow={{ ratio: '17 / 15', position: '100% 50%' }}
          alt="A bot pulling facts out of a chat and saving them to its context page."
        />
      </section>

      <section>
        <h2>Workers do the coding</h2>
        <p>
          The bot gives each task to a worker in its own git worktree, so your checkout stays clean.
          When a worker finishes or gets stuck, the bot wakes up and deals with it. You don't have
          to watch.
        </p>
        <AppClip
          src={workersVideo}
          poster={workersPoster}
          ratio="16 / 10"
          narrow={{ ratio: '4 / 5', position: '100% 50%' }}
          alt="An owl bot with its workers finishing one by one, then the code change one of them made."
        />
        <div className="columns">
          <div>
            <h3>Out of quota? It continues later</h3>
            <p>
              If your five-hour limit is almost used up and there is still work to do, the bot books
              itself a follow-up for just after the reset.
            </p>
          </div>
          <div>
            <h3>Change models mid-chat</h3>
            <p>
              Start with Claude and finish with Codex. The conversation comes along, either in full
              or as a summary.
            </p>
          </div>
        </div>
      </section>

      <section className="phone">
        <div>
          <h2>Answer from your phone</h2>
          <p>
            Bots message you on Telegram. Reply to a message and your answer goes to the bot that
            sent it. You can approve a permission request there too, or stop a bot.
          </p>
          <p>
            For the whole app on your phone, run your own relay. It passes encrypted traffic along
            and can't read it, and your computer needs no open ports.
          </p>
        </div>
        <div className="media" style={frameStyle({ ratio: '390 / 844' })}>
          <img src={phone} alt="A bot chat in the mahcode phone app." loading="lazy" />
        </div>
      </section>

      <section>
        <h2>Also included</h2>
        <dl className="also">
          {ALSO_INCLUDED.map(([term, text]) => (
            <div key={term}>
              <dt>{term}</dt>
              <dd>{text}</dd>
            </div>
          ))}
        </dl>
      </section>

      <section>
        <h2>Pick a face</h2>
        <p>There are 37 of them.</p>
        <div className="gallery">
          {BOT_GALLERY.map((bot, i) => (
            <BotAvatar key={bot.name} bot={bot} label={bot.name} delaySeconds={i * 0.7} />
          ))}
        </div>
      </section>

      <section>
        <h2>Install it</h2>
        <CopyText text={INSTALL_COMMAND} command />
        <p>Or paste this into the coding agent you already use:</p>
        <CopyText text={AGENT_PROMPTS.daemon} />
      </section>
    </div>
  );
}
