/** Where the character stands: sizes, the room made for it, and what is remembered. */

export type CharacterSize = 'small' | 'medium' | 'large';

export const CHARACTER_HEIGHT: Record<CharacterSize, number> = { small: 220, medium: 300, large: 400 };
/** Width of the box for a height of 1. */
export const CHARACTER_ASPECT = 0.66;

/** Widest the transcript and composer get (`max-w-[46rem]`). */
const CONTENT_WIDTH = 736;
/** Room the chat keeps for itself before the character shrinks. */
const MIN_CHAT_WIDTH = 360;
/** Below this width the character is not worth showing. */
const MIN_BOX_WIDTH = 100;
/** The box edge is empty, so it may sit this far over the content. */
const EDGE_OVERLAP = 0;
const MARGIN = 4;

export interface ChatArea {
  /** Size of the whole chat column, composer included. */
  width: number;
  height: number;
  /** Height of the composer block under the transcript. */
  composer: number;
  /** Width taken on the right by the overview panel. */
  inset: number;
}

/** A spot as distances from the right and bottom edges of the chat area. */
export interface Spot {
  right: number;
  bottom: number;
}

export interface Placement {
  width: number;
  height: number;
  spot: Spot;
  /** Extra right padding of the transcript so no message is under the character. */
  reserve: number;
}

export function clampSpot(spot: Spot, area: ChatArea, width: number, height: number): Spot {
  const limit = (value: number, max: number) => Math.round(Math.min(Math.max(value, 0), Math.max(max, 0)));
  return { right: limit(spot.right, area.width - width), bottom: limit(spot.bottom, area.height - height) };
}

/**
 * The box of the character. Without a remembered spot it stands on the top line
 * of the composer, at its right end. Returns null when there is no room.
 */
export function placeCharacter(area: ChatArea, size: CharacterSize, custom: Spot | null): Placement | null {
  const open = area.width - area.inset;
  const above = area.height - area.composer - MARGIN;
  // Put somewhere by hand, it needs no room of its own.
  const tallest = custom
    ? Math.min(area.height - MARGIN, (open * 0.5) / CHARACTER_ASPECT)
    : Math.min(above, (open - MIN_CHAT_WIDTH) / CHARACTER_ASPECT);
  const height = Math.min(CHARACTER_HEIGHT[size], tallest);
  const width = Math.round(height * CHARACTER_ASPECT);
  if (width < MIN_BOX_WIDTH) return null;
  const tall = Math.round(height);
  if (custom) return { width, height: tall, spot: clampSpot(custom, area, width, tall), reserve: 0 };

  const composerRight = (open + Math.min(CONTENT_WIDTH, open - 24)) / 2;
  const left = Math.min(composerRight - EDGE_OVERLAP, open - width - MARGIN);
  const spot = clampSpot({ right: area.width - left - width, bottom: area.composer }, area, width, tall);
  // The transcript is centred with 32px of padding; see `Transcript`.
  const footprint = width + MARGIN - EDGE_OVERLAP;
  const reserve = Math.max(0, Math.min(footprint - 32, 2 * footprint - (open - CONTENT_WIDTH)));
  return { width, height: tall, spot, reserve: Math.ceil(reserve) };
}

export interface CharacterPrefs {
  size: CharacterSize;
  hidden: boolean;
  spot: Spot | null;
}

export const DEFAULT_PREFS: CharacterPrefs = { size: 'medium', hidden: false, spot: null };

const keyOf = (serverId: string, botId: string) => `mahcode.avatar3d.${serverId}.${botId}`;

export function loadPrefs(serverId: string, botId: string): CharacterPrefs {
  try {
    const raw = JSON.parse(localStorage.getItem(keyOf(serverId, botId)) ?? 'null') as Partial<CharacterPrefs> | null;
    if (!raw) return DEFAULT_PREFS;
    const spot = raw.spot;
    return {
      size: raw.size && raw.size in CHARACTER_HEIGHT ? raw.size : 'medium',
      hidden: raw.hidden === true,
      spot: spot && Number.isFinite(spot.right) && Number.isFinite(spot.bottom) ? spot : null,
    };
  } catch {
    return DEFAULT_PREFS;
  }
}

export function savePrefs(serverId: string, botId: string, prefs: CharacterPrefs): void {
  try {
    localStorage.setItem(keyOf(serverId, botId), JSON.stringify(prefs));
  } catch {
    // Full or blocked storage: the choice lasts until reload.
  }
}
