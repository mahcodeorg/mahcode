import alpacaSrc from '../../assets/bot-animated/alpaca.webp';
import amberIndustrialSrc from '../../assets/bot-animated/amber-industrial.webp';
import arcticFoxSrc from '../../assets/bot-animated/arctic-fox.webp';
import axolotlSrc from '../../assets/bot-animated/axolotl.webp';
import babyDragonSrc from '../../assets/bot-animated/baby-dragon.webp';
import bumbleSrc from '../../assets/bot-animated/bumble.webp';
import capybaraSrc from '../../assets/bot-animated/capybara.webp';
import cassetteBotSrc from '../../assets/bot-animated/cassette-bot.webp';
import chameleonSrc from '../../assets/bot-animated/chameleon.webp';
import copperLanternSrc from '../../assets/bot-animated/copper-lantern.webp';
import coralCatSrc from '../../assets/bot-animated/coral-cat.webp';
import cosmicVioletSrc from '../../assets/bot-animated/cosmic-violet.webp';
import deerFawnSrc from '../../assets/bot-animated/deer-fawn.webp';
import emeraldFrogSrc from '../../assets/bot-animated/emerald-frog.webp';
import fruitBatSrc from '../../assets/bot-animated/fruit-bat.webp';
import hamsterSrc from '../../assets/bot-animated/hamster.webp';
import hedgehogSrc from '../../assets/bot-animated/hedgehog.webp';
import highlandCalfSrc from '../../assets/bot-animated/highland-calf.webp';
import koalaSrc from '../../assets/bot-animated/koala.webp';
import koiDiverSrc from '../../assets/bot-animated/koi-diver.webp';
import ladybirdSrc from '../../assets/bot-animated/ladybird.webp';
import lavenderAntennaSrc from '../../assets/bot-animated/lavender-antenna.webp';
import midnightOwlSrc from '../../assets/bot-animated/midnight-owl.webp';
import mintCubeSrc from '../../assets/bot-animated/mint-cube.webp';
import mossBotSrc from '../../assets/bot-animated/moss-bot.webp';
import otterSrc from '../../assets/bot-animated/otter.webp';
import pandaPodSrc from '../../assets/bot-animated/panda-pod.webp';
import pearlMinimalSrc from '../../assets/bot-animated/pearl-minimal.webp';
import penguinSrc from '../../assets/bot-animated/penguin.webp';
import quokkaSrc from '../../assets/bot-animated/quokka.webp';
import raccoonSrc from '../../assets/bot-animated/raccoon.webp';
import redPandaSrc from '../../assets/bot-animated/red-panda.webp';
import retroGameboySrc from '../../assets/bot-animated/retro-gameboy.webp';
import roseBunnySrc from '../../assets/bot-animated/rose-bunny.webp';
import sakuraBotSrc from '../../assets/bot-animated/sakura-bot.webp';
import seaTurtleSrc from '../../assets/bot-animated/sea-turtle.webp';
import sealPupSrc from '../../assets/bot-animated/seal-pup.webp';
import shibaSrc from '../../assets/bot-animated/shiba.webp';
import skySphereSrc from '../../assets/bot-animated/sky-sphere.webp';
import slothSrc from '../../assets/bot-animated/sloth.webp';
import snowOwlSrc from '../../assets/bot-animated/snow-owl.webp';
import tabbyKittenSrc from '../../assets/bot-animated/tabby-kitten.webp';
import tangerineTvSrc from '../../assets/bot-animated/tangerine-tv.webp';
import tealAstronautSrc from '../../assets/bot-animated/teal-astronaut.webp';
import toucanSrc from '../../assets/bot-animated/toucan.webp';
import whiteWolfSrc from '../../assets/bot-animated/white-wolf.webp';
import type { BotView } from '../../api/bots';
import { characterOfIcon } from '../avatar3d/catalog';

export interface BotAvatarDefinition {
  slug: string;
  label: string;
  src: string;
}

export interface ResolvedBotAvatar extends BotAvatarDefinition {
  /** Zero-based position in `BOT_ANIMATED_AVATARS`. */
  index: number;
  /** Canonical persisted icon id (`avatar:<200 + index>`). */
  id: string;
}

/**
 * First persisted numeric id for animated robot avatars (`avatar:200`..).
 * Ids `0..199` belonged to the retired static sprite sheets.
 */
export const BOT_AVATAR_FIRST_ID = 200;

/**
 * Fixed modulus used to map retired static ids (`0..199`) onto the original
 * 11 robots. Kept separate from `BOT_ANIMATED_AVATARS.length` so appending new
 * robots later never changes which robot an existing bot resolves to.
 */
export const RETIRED_AVATAR_SPREAD = 11;

/**
 * Ordered list of animated bot avatar strips (indices `200..`).
 * Each asset is an opaque 1536×256 strip of six 256×256 frames on `#12141a`:
 * 0 idle, 1 blink, 2 thinking, 3 happy, 4 question, 5 sleepy.
 *
 * APPEND-ONLY: the array position is persisted in user data as `avatar:<200 + index>`.
 * Do not reorder or remove existing entries.
 */
export const BOT_ANIMATED_AVATARS: readonly BotAvatarDefinition[] = [
  { slug: 'lavender-antenna', label: 'Lavender Antenna', src: lavenderAntennaSrc },
  { slug: 'mint-cube', label: 'Mint Cube', src: mintCubeSrc },
  { slug: 'coral-cat', label: 'Coral Cat', src: coralCatSrc },
  { slug: 'sky-sphere', label: 'Sky Sphere', src: skySphereSrc },
  { slug: 'amber-industrial', label: 'Amber Industrial', src: amberIndustrialSrc },
  { slug: 'emerald-frog', label: 'Emerald Frog', src: emeraldFrogSrc },
  { slug: 'rose-bunny', label: 'Rose Bunny', src: roseBunnySrc },
  { slug: 'midnight-owl', label: 'Midnight Owl', src: midnightOwlSrc },
  { slug: 'tangerine-tv', label: 'Tangerine TV', src: tangerineTvSrc },
  { slug: 'pearl-minimal', label: 'Pearl Minimal', src: pearlMinimalSrc },
  { slug: 'teal-astronaut', label: 'Teal Astronaut', src: tealAstronautSrc },
  { slug: 'arctic-fox', label: 'Arctic Fox', src: arcticFoxSrc },
  { slug: 'red-panda', label: 'Red Panda', src: redPandaSrc },
  { slug: 'shiba', label: 'Shiba', src: shibaSrc },
  { slug: 'otter', label: 'Otter', src: otterSrc },
  { slug: 'penguin', label: 'Penguin', src: penguinSrc },
  { slug: 'tabby-kitten', label: 'Tabby Kitten', src: tabbyKittenSrc },
  { slug: 'koala', label: 'Koala', src: koalaSrc },
  { slug: 'axolotl', label: 'Axolotl', src: axolotlSrc },
  { slug: 'baby-dragon', label: 'Baby Dragon', src: babyDragonSrc },
  { slug: 'snow-owl', label: 'Snow Owl', src: snowOwlSrc },
  { slug: 'panda-pod', label: 'Panda Pod', src: pandaPodSrc },
  { slug: 'koi-diver', label: 'Koi Diver', src: koiDiverSrc },
  { slug: 'bumble', label: 'Bumble', src: bumbleSrc },
  { slug: 'cosmic-violet', label: 'Cosmic Violet', src: cosmicVioletSrc },
  { slug: 'retro-gameboy', label: 'Pocket Console', src: retroGameboySrc },
  { slug: 'ladybird', label: 'Ladybird', src: ladybirdSrc },
  { slug: 'capybara', label: 'Capybara', src: capybaraSrc },
  { slug: 'hedgehog', label: 'Hedgehog', src: hedgehogSrc },
  { slug: 'seal-pup', label: 'Seal Pup', src: sealPupSrc },
  { slug: 'raccoon', label: 'Raccoon', src: raccoonSrc },
  { slug: 'quokka', label: 'Quokka', src: quokkaSrc },
  { slug: 'highland-calf', label: 'Highland Calf', src: highlandCalfSrc },
  { slug: 'hamster', label: 'Hamster', src: hamsterSrc },
  { slug: 'sloth', label: 'Sloth', src: slothSrc },
  { slug: 'deer-fawn', label: 'Fawn', src: deerFawnSrc },
  { slug: 'white-wolf', label: 'White Wolf', src: whiteWolfSrc },
  { slug: 'alpaca', label: 'Alpaca', src: alpacaSrc },
  { slug: 'chameleon', label: 'Chameleon', src: chameleonSrc },
  { slug: 'copper-lantern', label: 'Copper Lantern', src: copperLanternSrc },
  { slug: 'toucan', label: 'Toucan', src: toucanSrc },
  { slug: 'sea-turtle', label: 'Sea Turtle', src: seaTurtleSrc },
  { slug: 'moss-bot', label: 'Moss Bot', src: mossBotSrc },
  { slug: 'fruit-bat', label: 'Fruit Bat', src: fruitBatSrc },
  { slug: 'sakura-bot', label: 'Sakura Bot', src: sakuraBotSrc },
  { slug: 'cassette-bot', label: 'Cassette Bot', src: cassetteBotSrc },
];

export const BOT_ANIMATED_AVATAR_COUNT = BOT_ANIMATED_AVATARS.length;

export type BotAvatarMood = 'idle' | 'thinking' | 'happy' | 'question' | 'sleepy';

/** Frame index within each 6-frame animated avatar strip for a given mood. */
export const BOT_AVATAR_MOOD_FRAME: Readonly<Record<BotAvatarMood, number>> = {
  idle: 0,
  thinking: 2,
  happy: 3,
  question: 4,
  sleepy: 5,
};

/**
 * Resolve any persisted bot `icon` string to one of the animated robot avatars.
 * - Current ids (`avatar:200..` or bare `200..`) map directly by offset.
 * - Retired static ids (`0..199`, `avatar:<n>` or bare `<n>`) map deterministically
 *   via `n % RETIRED_AVATAR_SPREAD`.
 * - Legacy names, empty, unknown, and out-of-range values fall back to index 0
 *   (Lavender Antenna).
 */
export function resolveBotAvatar(icon: string): ResolvedBotAvatar {
  const trimmed = icon.trim();
  // A 3D character is shown small as its own picture strip.
  const character = characterOfIcon(trimmed);
  if (character) {
    return { slug: character.id, label: character.name, src: character.portrait, index: 0, id: character.icon };
  }
  const raw = trimmed.startsWith('avatar:') ? trimmed.slice('avatar:'.length) : trimmed;
  let index = 0;

  if (/^\d+$/.test(raw)) {
    const parsed = Number.parseInt(raw, 10);
    if (Number.isInteger(parsed) && parsed >= 0) {
      if (parsed >= BOT_AVATAR_FIRST_ID && parsed < BOT_AVATAR_FIRST_ID + BOT_ANIMATED_AVATARS.length) {
        index = parsed - BOT_AVATAR_FIRST_ID;
      } else if (parsed < BOT_AVATAR_FIRST_ID) {
        index = parsed % RETIRED_AVATAR_SPREAD;
      }
    }
  }

  const avatar = BOT_ANIMATED_AVATARS[index] ?? BOT_ANIMATED_AVATARS[0]!;
  const resolvedIndex = BOT_ANIMATED_AVATARS[index] ? index : 0;
  return {
    ...avatar,
    index: resolvedIndex,
    id: `avatar:${BOT_AVATAR_FIRST_ID + resolvedIndex}`,
  };
}

/**
 * Resolve a bot's current visual mood for animated avatars.
 * Precedence: compacting -> sleepy; attention -> question; status running -> thinking;
 * managed sessions running -> sleepy; unread -> happy; else idle.
 */
export function botAvatarMood(
  bot: Pick<BotView, 'status' | 'unread' | 'attention'> & { compacting?: BotView['compacting'] },
  runningManagedCount = 0,
  compacting = false,
): BotAvatarMood {
  if (compacting || bot.compacting) return 'sleepy';
  if (bot.attention) return 'question';
  if (bot.status === 'running') return 'thinking';
  if (runningManagedCount > 0) return 'sleepy';
  if (bot.unread) return 'happy';
  return 'idle';
}
