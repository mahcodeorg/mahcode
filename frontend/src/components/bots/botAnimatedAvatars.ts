import alpacaSrc from '../../assets/bot-animated/alpaca.webp';
import amberIndustrialSrc from '../../assets/bot-animated/amber-industrial.webp';
import arcadeBotSrc from '../../assets/bot-animated/arcade-bot.webp';
import arcticFoxSrc from '../../assets/bot-animated/arctic-fox.webp';
import astroCatBotSrc from '../../assets/bot-animated/astro-cat-bot.webp';
import axolotlSrc from '../../assets/bot-animated/axolotl.webp';
import babyDragonSrc from '../../assets/bot-animated/baby-dragon.webp';
import bobaBotSrc from '../../assets/bot-animated/boba-bot.webp';
import bumbleSrc from '../../assets/bot-animated/bumble.webp';
import capybaraSrc from '../../assets/bot-animated/capybara.webp';
import cassetteBotSrc from '../../assets/bot-animated/cassette-bot.webp';
import chameleonSrc from '../../assets/bot-animated/chameleon.webp';
import clockworkBotSrc from '../../assets/bot-animated/clockwork-bot.webp';
import cloudBotSrc from '../../assets/bot-animated/cloud-bot.webp';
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
import matchaCupSrc from '../../assets/bot-animated/matcha-cup.webp';
import midnightOwlSrc from '../../assets/bot-animated/midnight-owl.webp';
import mintCubeSrc from '../../assets/bot-animated/mint-cube.webp';
import mossBotSrc from '../../assets/bot-animated/moss-bot.webp';
import otterSrc from '../../assets/bot-animated/otter.webp';
import pandaPodSrc from '../../assets/bot-animated/panda-pod.webp';
import pearlMinimalSrc from '../../assets/bot-animated/pearl-minimal.webp';
import penguinSrc from '../../assets/bot-animated/penguin.webp';
import prismBotSrc from '../../assets/bot-animated/prism-bot.webp';
import pufferfishSrc from '../../assets/bot-animated/pufferfish.webp';
import quokkaSrc from '../../assets/bot-animated/quokka.webp';
import raccoonSrc from '../../assets/bot-animated/raccoon.webp';
import redPandaSrc from '../../assets/bot-animated/red-panda.webp';
import retroGameboySrc from '../../assets/bot-animated/retro-gameboy.webp';
import roseBunnySrc from '../../assets/bot-animated/rose-bunny.webp';
import sakuraBotSrc from '../../assets/bot-animated/sakura-bot.webp';
import samuraiBotSrc from '../../assets/bot-animated/samurai-bot.webp';
import seaTurtleSrc from '../../assets/bot-animated/sea-turtle.webp';
import sealPupSrc from '../../assets/bot-animated/seal-pup.webp';
import shibaSrc from '../../assets/bot-animated/shiba.webp';
import skySphereSrc from '../../assets/bot-animated/sky-sphere.webp';
import slothSrc from '../../assets/bot-animated/sloth.webp';
import snowOwlSrc from '../../assets/bot-animated/snow-owl.webp';
import sugarGliderSrc from '../../assets/bot-animated/sugar-glider.webp';
import tabbyKittenSrc from '../../assets/bot-animated/tabby-kitten.webp';
import tangerineTvSrc from '../../assets/bot-animated/tangerine-tv.webp';
import tealAstronautSrc from '../../assets/bot-animated/teal-astronaut.webp';
import terrariumBotSrc from '../../assets/bot-animated/terrarium-bot.webp';
import toucanSrc from '../../assets/bot-animated/toucan.webp';
import vinylBotSrc from '../../assets/bot-animated/vinyl-bot.webp';
import whiteWolfSrc from '../../assets/bot-animated/white-wolf.webp';
import type { BotView } from '../../api/bots';
import { characterOfIcon } from '../avatar3d/catalog';
import { findBackdropAvatar, findFlatIconAvatar } from './botStaticAvatars';

export type BotAnimatedAvatarCategory = 'robot' | 'animal';

export interface BotAvatarDefinition {
  slug: string;
  label: string;
  src: string;
  category: BotAnimatedAvatarCategory;
}

export interface ResolvedBotAvatar extends BotAvatarDefinition {
  /** Zero-based position in `BOT_ANIMATED_AVATARS`. */
  index: number;
  /** Canonical persisted icon id (`avatar:<200 + index>`). */
  id: string;
}

export interface BotAvatarDisplayMeta {
  id: string;
  label: string;
  category: 'robot' | 'animal' | 'icon' | 'backdrop' | '3d';
  categoryLabel: string;
  isStatic: boolean;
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
  { slug: 'lavender-antenna', label: 'Lavender Antenna', src: lavenderAntennaSrc, category: 'robot' },
  { slug: 'mint-cube', label: 'Mint Cube', src: mintCubeSrc, category: 'robot' },
  { slug: 'coral-cat', label: 'Coral Cat', src: coralCatSrc, category: 'robot' },
  { slug: 'sky-sphere', label: 'Sky Sphere', src: skySphereSrc, category: 'robot' },
  { slug: 'amber-industrial', label: 'Amber Industrial', src: amberIndustrialSrc, category: 'robot' },
  { slug: 'emerald-frog', label: 'Emerald Frog', src: emeraldFrogSrc, category: 'robot' },
  { slug: 'rose-bunny', label: 'Rose Bunny', src: roseBunnySrc, category: 'robot' },
  { slug: 'midnight-owl', label: 'Midnight Owl', src: midnightOwlSrc, category: 'robot' },
  { slug: 'tangerine-tv', label: 'Tangerine TV', src: tangerineTvSrc, category: 'robot' },
  { slug: 'pearl-minimal', label: 'Pearl Minimal', src: pearlMinimalSrc, category: 'robot' },
  { slug: 'teal-astronaut', label: 'Teal Astronaut', src: tealAstronautSrc, category: 'robot' },
  { slug: 'arctic-fox', label: 'Arctic Fox', src: arcticFoxSrc, category: 'animal' },
  { slug: 'red-panda', label: 'Red Panda', src: redPandaSrc, category: 'animal' },
  { slug: 'shiba', label: 'Shiba', src: shibaSrc, category: 'animal' },
  { slug: 'otter', label: 'Otter', src: otterSrc, category: 'animal' },
  { slug: 'penguin', label: 'Penguin', src: penguinSrc, category: 'animal' },
  { slug: 'tabby-kitten', label: 'Tabby Kitten', src: tabbyKittenSrc, category: 'animal' },
  { slug: 'koala', label: 'Koala', src: koalaSrc, category: 'animal' },
  { slug: 'axolotl', label: 'Axolotl', src: axolotlSrc, category: 'animal' },
  { slug: 'baby-dragon', label: 'Baby Dragon', src: babyDragonSrc, category: 'animal' },
  { slug: 'snow-owl', label: 'Snow Owl', src: snowOwlSrc, category: 'animal' },
  { slug: 'panda-pod', label: 'Panda Pod', src: pandaPodSrc, category: 'robot' },
  { slug: 'koi-diver', label: 'Koi Diver', src: koiDiverSrc, category: 'robot' },
  { slug: 'bumble', label: 'Bumble', src: bumbleSrc, category: 'robot' },
  { slug: 'cosmic-violet', label: 'Cosmic Violet', src: cosmicVioletSrc, category: 'robot' },
  { slug: 'retro-gameboy', label: 'Pocket Console', src: retroGameboySrc, category: 'robot' },
  { slug: 'ladybird', label: 'Ladybird', src: ladybirdSrc, category: 'robot' },
  { slug: 'capybara', label: 'Capybara', src: capybaraSrc, category: 'animal' },
  { slug: 'hedgehog', label: 'Hedgehog', src: hedgehogSrc, category: 'animal' },
  { slug: 'seal-pup', label: 'Seal Pup', src: sealPupSrc, category: 'animal' },
  { slug: 'raccoon', label: 'Raccoon', src: raccoonSrc, category: 'animal' },
  { slug: 'quokka', label: 'Quokka', src: quokkaSrc, category: 'animal' },
  { slug: 'highland-calf', label: 'Highland Calf', src: highlandCalfSrc, category: 'animal' },
  { slug: 'hamster', label: 'Hamster', src: hamsterSrc, category: 'animal' },
  { slug: 'sloth', label: 'Sloth', src: slothSrc, category: 'animal' },
  { slug: 'deer-fawn', label: 'Fawn', src: deerFawnSrc, category: 'animal' },
  { slug: 'white-wolf', label: 'White Wolf', src: whiteWolfSrc, category: 'animal' },
  { slug: 'alpaca', label: 'Alpaca', src: alpacaSrc, category: 'animal' },
  { slug: 'chameleon', label: 'Chameleon', src: chameleonSrc, category: 'animal' },
  { slug: 'copper-lantern', label: 'Copper Lantern', src: copperLanternSrc, category: 'robot' },
  { slug: 'toucan', label: 'Toucan', src: toucanSrc, category: 'animal' },
  { slug: 'sea-turtle', label: 'Sea Turtle', src: seaTurtleSrc, category: 'animal' },
  { slug: 'moss-bot', label: 'Moss Bot', src: mossBotSrc, category: 'robot' },
  { slug: 'fruit-bat', label: 'Fruit Bat', src: fruitBatSrc, category: 'animal' },
  { slug: 'sakura-bot', label: 'Sakura Bot', src: sakuraBotSrc, category: 'robot' },
  { slug: 'cassette-bot', label: 'Cassette Bot', src: cassetteBotSrc, category: 'robot' },
  { slug: 'pufferfish', label: 'Pufferfish', src: pufferfishSrc, category: 'animal' },
  { slug: 'matcha-cup', label: 'Matcha Cup', src: matchaCupSrc, category: 'robot' },
  { slug: 'sugar-glider', label: 'Sugar Glider', src: sugarGliderSrc, category: 'animal' },
  { slug: 'cloud-bot', label: 'Cloud Bot', src: cloudBotSrc, category: 'robot' },
  { slug: 'boba-bot', label: 'Boba Bot', src: bobaBotSrc, category: 'robot' },
  { slug: 'clockwork-bot', label: 'Clockwork Bot', src: clockworkBotSrc, category: 'robot' },
  { slug: 'prism-bot', label: 'Prism Bot', src: prismBotSrc, category: 'robot' },
  { slug: 'samurai-bot', label: 'Samurai Bot', src: samuraiBotSrc, category: 'robot' },
  { slug: 'vinyl-bot', label: 'Vinyl Bot', src: vinylBotSrc, category: 'robot' },
  { slug: 'terrarium-bot', label: 'Terrarium Bot', src: terrariumBotSrc, category: 'robot' },
  { slug: 'astro-cat-bot', label: 'Astro Cat Bot', src: astroCatBotSrc, category: 'robot' },
  { slug: 'arcade-bot', label: 'Arcade Bot', src: arcadeBotSrc, category: 'robot' },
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
    return {
      slug: character.id,
      label: character.name,
      src: character.portrait,
      category: 'robot',
      index: 0,
      id: character.icon,
    };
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
 * Resolve display metadata (id, label, category, categoryLabel) for any
 * supported bot avatar value: `icon:*`, `backdrop:*`, `3d:*`, or `avatar:*`.
 */
export function resolveBotAvatarDisplay(icon: string): BotAvatarDisplayMeta {
  const flatIcon = findFlatIconAvatar(icon);
  if (flatIcon) {
    return {
      id: flatIcon.id,
      label: flatIcon.label,
      category: 'icon',
      categoryLabel: 'Flat Icon',
      isStatic: true,
    };
  }
  const backdrop = findBackdropAvatar(icon);
  if (backdrop) {
    return {
      id: backdrop.id,
      label: backdrop.label,
      category: 'backdrop',
      categoryLabel: 'Backdrop',
      isStatic: true,
    };
  }
  const character = characterOfIcon(icon.trim());
  if (character) {
    return {
      id: character.icon,
      label: character.name,
      category: '3d',
      categoryLabel: '3D Character',
      isStatic: false,
    };
  }
  const resolved = resolveBotAvatar(icon);
  return {
    id: resolved.id,
    label: resolved.label,
    category: resolved.category,
    categoryLabel: resolved.category === 'animal' ? 'Animal' : 'Robot',
    isStatic: false,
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
