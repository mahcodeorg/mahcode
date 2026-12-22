import amberIndustrialSrc from '../../assets/bot-animated/amber-industrial.webp';
import coralCatSrc from '../../assets/bot-animated/coral-cat.webp';
import emeraldFrogSrc from '../../assets/bot-animated/emerald-frog.webp';
import lavenderAntennaSrc from '../../assets/bot-animated/lavender-antenna.webp';
import midnightOwlSrc from '../../assets/bot-animated/midnight-owl.webp';
import mintCubeSrc from '../../assets/bot-animated/mint-cube.webp';
import pearlMinimalSrc from '../../assets/bot-animated/pearl-minimal.webp';
import roseBunnySrc from '../../assets/bot-animated/rose-bunny.webp';
import skySphereSrc from '../../assets/bot-animated/sky-sphere.webp';
import tangerineTvSrc from '../../assets/bot-animated/tangerine-tv.webp';
import tealAstronautSrc from '../../assets/bot-animated/teal-astronaut.webp';
import type { BotView } from '../../api/bots';

export interface AnimatedBotAvatar {
  slug: string;
  label: string;
  src: string;
}

/** Number of static avatars across the two 10×10 sprite sheets (`0..199`). */
export const BOT_STATIC_AVATAR_COUNT = 200;

/**
 * Ordered list of animated bot avatar strips (indices `200..`).
 * Each asset is an opaque 1536×256 strip of six 256×256 frames on `#12141a`:
 * 0 idle, 1 blink, 2 thinking, 3 happy, 4 question, 5 sleepy.
 *
 * APPEND-ONLY: the array position is persisted in user data as `avatar:<200 + index>`.
 * Do not reorder or remove existing entries.
 */
export const BOT_ANIMATED_AVATARS: readonly AnimatedBotAvatar[] = [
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
