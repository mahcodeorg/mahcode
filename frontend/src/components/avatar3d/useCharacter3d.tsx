/**
 * The one way into the 3D characters from a chat: give it the bot and what it is
 * doing, place `layer` over the chat column and pad the transcript by `reserve`.
 * Does nothing for any bot without a 3D character, and three.js is only loaded
 * once a character is on screen.
 */
import { useCallback, useEffect, useLayoutEffect, useState, type RefObject } from 'react';
import type { ApiClient } from '../../api/http';
import { isPersonalBot, type BotView } from '../../api/bots';
import type { MahcodeSocket } from '../../api/ws';
import { BotAvatar } from '../bots/BotAvatar';
import { characterOfIcon } from './catalog';
import { CharacterFigure } from './CharacterFigure';
import { characterMood } from './mood';
import { useSoleCharacter } from './owner';
import {
  DEFAULT_PREFS,
  loadPrefs,
  placeCharacter,
  savePrefs,
  type CharacterPrefs,
  type ChatArea,
} from './placement';
import { useMediaQuery } from './useMediaQuery';

/** Phones use the picture only. */
export const DESKTOP_QUERY = '(min-width: 768px)';
const REPLY_JOY_MS = 4500;
const TALK_MS = 450;

export interface Character3dOptions {
  api: ApiClient;
  socket?: MahcodeSocket;
  serverId: string;
  bot: BotView | null;
  running: boolean;
  compacting: boolean;
  asking: boolean;
  waitingOn: number;
  /** Length of the reply being streamed, or 0. */
  streamed: number;
  /** Width taken by the overview panel. */
  inset: number;
  /** The transcript block; the composer is what follows it. */
  transcriptRef: RefObject<HTMLDivElement | null>;
}

/** True for a while after `value` changes to something `when` accepts. */
function useLately<T>(value: T, ms: number, when: (next: T, previous: T) => boolean): boolean {
  const [previous, setPrevious] = useState(value);
  const [mark, setMark] = useState(0);
  if (previous !== value) {
    setPrevious(value);
    if (when(value, previous)) setMark((n) => n + 1);
    else if (mark !== 0 && value === 0) setMark(0);
  }
  const [expired, setExpired] = useState(0);
  useEffect(() => {
    if (mark === 0) return;
    const timer = setTimeout(() => setExpired(mark), ms);
    return () => clearTimeout(timer);
  }, [mark, ms]);
  return mark !== 0 && expired !== mark;
}

function useChatArea(
  layer: HTMLDivElement | null,
  transcriptRef: RefObject<HTMLDivElement | null>,
  inset: number,
): ChatArea | null {
  const [size, setSize] = useState({ width: 0, height: 0, composer: 0 });
  useLayoutEffect(() => {
    if (!layer) return;
    const transcript = transcriptRef.current;
    const measure = () => {
      const width = layer.clientWidth;
      const height = layer.clientHeight;
      const composer = Math.max(0, height - (transcript?.offsetHeight ?? height));
      setSize((old) =>
        old.width === width && old.height === height && old.composer === composer ? old : { width, height, composer },
      );
    };
    measure();
    if (typeof ResizeObserver === 'undefined') return;
    const observer = new ResizeObserver(measure);
    observer.observe(layer);
    if (transcript) observer.observe(transcript);
    return () => observer.disconnect();
  }, [layer, transcriptRef]);
  return size.width > 0 ? { ...size, inset } : null;
}

export function useCharacter3d(options: Character3dOptions) {
  const { api, socket, serverId, bot, inset, transcriptRef } = options;
  const character = bot && isPersonalBot(bot) ? characterOfIcon(bot.icon) : null;
  const desktop = useMediaQuery(DESKTOP_QUERY);
  const still = useMediaQuery('(prefers-reduced-motion: reduce)');
  const wanted = character !== null && desktop;
  const owns = useSoleCharacter(wanted);

  const botId = bot?.id ?? '';
  const [stored, setStored] = useState<{ key: string; prefs: CharacterPrefs }>({ key: '', prefs: DEFAULT_PREFS });
  const key = `${serverId}:${botId}`;
  const prefs = stored.key === key ? stored.prefs : loadPrefs(serverId, botId);
  const change = useCallback(
    (patch: Partial<CharacterPrefs>) => {
      const next = { ...loadPrefs(serverId, botId), ...patch };
      savePrefs(serverId, botId, next);
      setStored({ key: `${serverId}:${botId}`, prefs: next });
    },
    [serverId, botId],
  );

  const newReply = useLately(options.running, REPLY_JOY_MS, (running) => !running);
  const talking = useLately(options.streamed, TALK_MS, (next, previous) => next > previous && previous > 0);
  const mood = characterMood({
    running: options.running,
    compacting: options.compacting,
    asking: options.asking || Boolean(bot?.attention),
    newReply: newReply || Boolean(bot?.unread),
    waitingOn: options.waitingOn,
  });

  const [layer, setLayer] = useState<HTMLDivElement | null>(null);
  const area = useChatArea(layer, transcriptRef, inset);
  const placement = area && owns && !prefs.hidden ? placeCharacter(area, prefs.size, prefs.spot) : null;

  const scroll = useCallback(
    (deltaY: number) => transcriptRef.current?.querySelector('.overflow-y-auto')?.scrollBy({ top: deltaY }),
    [transcriptRef],
  );

  if (!wanted || !character) return { reserve: 0, layer: null };

  return {
    reserve: placement?.reserve ?? 0,
    layer: (
      <div ref={setLayer} data-testid="character-3d-layer" className="pointer-events-none absolute inset-0 z-[4] overflow-hidden">
        {placement && area ? (
          <CharacterFigure
            key={`${key}:${character.id}`}
            api={api}
            socket={socket}
            serverId={serverId}
            botId={botId}
            character={character}
            area={area}
            placement={placement}
            size={prefs.size}
            mood={mood}
            talking={talking}
            still={still}
            onMove={(spot) => change({ spot })}
            onSize={(size) => change({ size })}
            onHide={() => change({ hidden: true })}
            onWheel={scroll}
          />
        ) : null}
        {owns && prefs.hidden && area ? (
          <button
            type="button"
            aria-label={`Show ${character.name}`}
            title={`Show ${character.name}`}
            onClick={() => change({ hidden: false })}
            className="pointer-events-auto absolute h-7 w-7 opacity-60 transition-opacity hover:opacity-100 focus-visible:opacity-100"
            style={{ right: area.inset + 6, bottom: area.composer + 6 }}
          >
            <BotAvatar icon={character.icon} sizeClass="h-7 w-7" roundedClass="rounded-full" animate={false} />
          </button>
        ) : null}
      </div>
    ),
  };
}
