import type { CSSProperties } from 'react';
import {
  AlarmClock,
  AppWindow,
  ArrowLeftRight,
  CalendarClock,
  EyeOff,
  Feather,
  FileText,
  FolderLock,
  GitCompareArrows,
  MessageSquareReply,
  MessagesSquare,
  NotebookPen,
  Plug,
  Scale,
  SquareTerminal,
  TimerReset,
  Users,
} from 'lucide-react';
import { Link } from 'react-router-dom';
import compactPoster from '../assets/app/compact-poster.webp';
import compactVideo from '../assets/app/compact.mp4';
import factsPoster from '../assets/app/facts-poster.webp';
import factsVideo from '../assets/app/facts.mp4';
import personalPoster from '../assets/app/personal-poster.webp';
import personalVideo from '../assets/app/personal.mp4';
import phone from '../assets/app/phone.webp';
import teamNarrowPoster from '../assets/app/team-narrow-poster.webp';
import teamNarrowVideo from '../assets/app/team-narrow.mp4';
import teamPoster from '../assets/app/team-poster.webp';
import teamVideo from '../assets/app/team.mp4';
import workersPoster from '../assets/app/workers-poster.webp';
import workersVideo from '../assets/app/workers.mp4';
import { AppClip } from '../components/AppClip';
import { BotAvatar } from '../components/BotAvatar';
import { CopyText } from '../components/CopyText';
import { DownloadChoices } from '../components/DownloadChoices';
import { frameStyle } from '../components/framing';
import { Icon } from '../components/Icon';
import { BOT_GALLERY, PERCHED_BOTS } from '../content/bots';
import { AGENT_PROMPTS, INSTALL_COMMAND } from '../content/downloadLinks';

const ALSO_INCLUDED = [
  [CalendarClock, 'Schedules', 'Run a bot every morning, every hour or just once.'],
  [SquareTerminal, 'Terminal', 'A full terminal app, if you prefer to stay there.'],
  [AppWindow, 'Your browser', 'Build it from source and bots can also work in your own Chrome.'],
  [FileText, 'Any file', 'Drop in a PDF, a Word document or a spreadsheet and the bot can read it.'],
  [
    GitCompareArrows,
    'Two computers',
    'Project bots on different machines can write to each other through a file in your Git repo.',
  ],
  [Scale, 'Open source', 'MIT or Apache 2.0.'],
  [
    NotebookPen,
    'Utility models',
    "A second model does the background work: it shortens long chats, keeps the bot's notes and writes handoffs. Set up a General and a Private one and choose per bot. Neither stands in for the other, and with no model to use, the work waits. Private only picks who gets that background text. The chat itself still goes to its own model.",
  ],
] as const;

const TEAMWORK = [
  [
    Users,
    'They know the neighbours',
    'Every bot in any of your projects, with its name and what it is for.',
  ],
  [
    MessagesSquare,
    'They ask the right one',
    "The question lands in that bot's chat. A busy bot gets it at its next step.",
  ],
  [
    MessageSquareReply,
    'They get an answer',
    'The other bot writes back, and the first one carries on with the work.',
  ],
] as const;

export function HomePage() {
  return (
    <div className="container">
      <section className="hero">
        <h1>Agents that thrive.</h1>
        <p>
          mahcode is where your agents get a life of their own. They know their neighbours and ask
          them for help. They keep notes, hire workers when a job gets big, and when the quota runs
          out, they sleep until the reset and pick up where they left off.
        </p>
        <p>
          They live on your computer and use the Claude Code, Codex or Antigravity login you already
          have, or API keys.
        </p>
        <DownloadChoices />
        <div className="hero__install">
          <p>Or run this in a terminal on Linux or a Mac:</p>
          <CopyText text={INSTALL_COMMAND} command />
          <Link to="/install">Other ways to install</Link>
        </div>
        <div className="stage">
          <AppClip
            src={teamVideo}
            poster={teamPoster}
            ratio="16 / 10"
            narrow={{ ratio: '4 / 5', position: '50% 50%' }}
            phone={{ src: teamNarrowVideo, poster: teamNarrowPoster }}
            alt="The mahcode app: a website bot looks up the other bots and asks the backend bot for water temperatures. The backend bot adds them and writes back, and the website bot finishes the page."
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

      <section>
        <h2>They talk to each other</h2>
        <p>
          The website bot needs something from the backend. It doesn't come to you. It looks up who
          does the backend and asks. You can open either chat, read along and step in.
        </p>
        <ol className="columns columns--three features features--steps">
          {TEAMWORK.map(([icon, title, text]) => (
            <li key={title}>
              <Icon of={icon} size={36} />
              <h3>{title}</h3>
              <p>{text}</p>
            </li>
          ))}
        </ol>
        <p>
          Personal bots can message each other too, so yours can ask your partner's bot what to
          bring home.
        </p>
      </section>

      <section>
        <h2>They don't eat much</h2>
        <div className="columns features">
          <div>
            <Icon of={Feather} size={36} />
            <h3>Light on memory</h3>
            <p>
              mahcode is written in Rust. Freshly started, it needs less than 40 MB of memory, and
              it is one single program to install.
            </p>
          </div>
          <div>
            <Icon of={Plug} size={36} />
            <h3>Open to others, MCP first</h3>
            <p>
              The home you give your agents is open to other tools too. Any MCP client can start
              sessions, message your bots and read along, for whatever you have in mind.
            </p>
          </div>
        </div>
      </section>

      <section className="split">
        <div>
          <h2>They never lose the thread</h2>
          <p>
            When a chat gets too long, the bot summarizes the older part and keeps your latest
            messages word for word. You can keep typing while it does that, and your message is
            answered right after. Nothing is deleted, so you can still scroll back to the first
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
          <h2>They keep a diary, and fact-check it</h2>
          <p>
            Decisions, preferences and open questions go on a page that the bot keeps up to date by
            itself. Every fact it picks up has to quote the message it came from, and a second check
            compares the two before it is saved.
          </p>
          <p>
            Later it goes over the page again and closes what is done or replaced. You can read it,
            edit it, pin things and undo changes.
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
        <h2>They hire help</h2>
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
        <div className="columns features">
          <div>
            <Icon of={TimerReset} size={36} />
            <h3>Out of quota? They sleep on it</h3>
            <p>
              With a Claude Code, Codex or Antigravity login, a bot that hits its limit books a
              wake-up for just after the reset. It can also book one ahead of time, when the
              five-hour limit is almost used up and there is still work to do. That is on for new
              bots.
            </p>
          </div>
          <div>
            <Icon of={ArrowLeftRight} size={36} />
            <h3>New brain, same memories</h3>
            <p>
              Start with Claude and finish with Codex. The conversation comes along, either in full
              or as a summary.
            </p>
          </div>
        </div>
      </section>

      <section>
        <h2>Some of them join the family</h2>
        <p>
          Not everything is a coding project. Make a bot for yourself or for someone close to you
          and send them an invite link. They chat with it on Telegram and don't have to install
          mahcode.
        </p>
        <AppClip
          src={personalVideo}
          poster={personalPoster}
          ratio="16 / 10"
          narrow={{ ratio: '4 / 5', position: '50% 50%' }}
          alt="A personal bot plans a week of dinners, then another one asks for a folder and is allowed to use it."
        />
        <div className="columns columns--three features">
          <div>
            <Icon of={FolderLock} size={36} />
            <h3>They stay in their room</h3>
            <p>
              Unless you unlock it, a personal bot can only open files in its own folder. If it needs
              another one it asks you, and you answer in the app or on Telegram.
            </p>
          </div>
          <div>
            <Icon of={EyeOff} size={36} />
            <h3>They can keep a secret</h3>
            <p>
              Turn on private chat and you no longer see their messages in the app. They are hidden,
              not encrypted.
            </p>
          </div>
          <div>
            <Icon of={AlarmClock} size={36} />
            <h3>They remember for you</h3>
            <p>Ask a bot to remind you, or to do something every week. It sets up the schedule itself.</p>
          </div>
        </div>
      </section>

      <section className="phone">
        <div>
          <h2>They text you</h2>
          <p>
            Bots message you on Telegram. Reply to a message and your answer goes to the bot that
            sent it. You can approve a permission request there too, or stop a bot. Voice messages
            work too, after a one-time download. They are turned into text on your own computer.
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
          {ALSO_INCLUDED.map(([icon, term, text]) => (
            <div key={term}>
              <dt>
                <Icon of={icon} size={30} />
                {term}
              </dt>
              <dd>{text}</dd>
            </div>
          ))}
        </dl>
      </section>

      <section>
        <h2>Pick a face</h2>
        <p>There are 46 of them.</p>
        <div className="gallery">
          {BOT_GALLERY.map((bot, i) => (
            <BotAvatar key={bot.name} bot={bot} label={bot.name} delaySeconds={i * 0.7} />
          ))}
        </div>
      </section>

      <section>
        <h2>Give them a home</h2>
        <CopyText text={INSTALL_COMMAND} command />
        <p>Or paste this into the coding agent you already use:</p>
        <CopyText text={AGENT_PROMPTS.daemon} />
      </section>
    </div>
  );
}
