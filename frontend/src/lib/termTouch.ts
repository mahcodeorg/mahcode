// Pure math for touch interaction with the xterm.js terminal: drag-to-scroll
// line accumulation, inertial momentum, alternate-screen scrolling, pinch
// font sizing and on-screen keyboard detection. Kept DOM-free for tests.

/** Finger travel (px) under which a touch still counts as a tap. */
export const TAP_SLOP_PX = 8;
/** Velocity samples older than this (ms) are ignored at release. */
export const VELOCITY_WINDOW_MS = 100;
/** Velocity multiplier per 16 ms frame while coasting. */
export const MOMENTUM_DECAY = 0.95;
/** Coasting stops below this speed (px/ms). */
export const MOMENTUM_MIN_VELOCITY = 0.03;
/** Fling speed cap (px/ms) so a wild flick doesn't jump thousands of lines. */
export const MOMENTUM_MAX_VELOCITY = 6;

export interface ScrollAccumulation {
  /** Whole lines to scroll now; positive scrolls toward the bottom. */
  lines: number;
  /** Fractional line carried into the next delta. */
  remainder: number;
}

/**
 * Converts a pixel delta into whole terminal lines, carrying the sub-line
 * remainder so slow drags still scroll. `deltaPx` is positive when the finger
 * moves up (content scrolls toward newer output, like native scrolling).
 */
export function accumulateScroll(remainder: number, deltaPx: number, cellHeight: number): ScrollAccumulation {
  if (!(cellHeight > 0) || !Number.isFinite(deltaPx)) return { lines: 0, remainder };
  const total = remainder + deltaPx / cellHeight;
  const lines = Math.trunc(total);
  return { lines, remainder: total - lines };
}

export interface TouchSample {
  t: number;
  y: number;
}

/** Appends a sample and drops those outside the velocity window. */
export function pushSample(samples: readonly TouchSample[], sample: TouchSample, windowMs = VELOCITY_WINDOW_MS): TouchSample[] {
  return [...samples, sample].filter((s) => sample.t - s.t <= windowMs);
}

/**
 * Release velocity in px/ms (positive = finger moving up) from the recent
 * samples. A finger that rested before lifting yields 0 (no fling).
 */
export function releaseVelocity(samples: readonly TouchSample[], now: number, windowMs = VELOCITY_WINDOW_MS): number {
  const recent = samples.filter((s) => now - s.t <= windowMs);
  if (recent.length < 2) return 0;
  const first = recent[0]!;
  const last = recent[recent.length - 1]!;
  const dt = last.t - first.t;
  if (dt <= 0) return 0;
  const v = (first.y - last.y) / dt;
  return Math.max(-MOMENTUM_MAX_VELOCITY, Math.min(MOMENTUM_MAX_VELOCITY, v));
}

/** One coasting frame: exponential decay over `dtMs`, distance by trapezoid. */
export function momentumStep(velocity: number, dtMs: number): { velocity: number; distance: number } {
  const dt = Math.max(0, Math.min(dtMs, 64)); // a stalled frame must not teleport
  const next = velocity * Math.pow(MOMENTUM_DECAY, dt / 16);
  const distance = ((velocity + next) / 2) * dt;
  return { velocity: Math.abs(next) < MOMENTUM_MIN_VELOCITY ? 0 : next, distance };
}

/**
 * Arrow-key sequence for scrolling an alternate-screen app (vim, less, htop)
 * that did not enable mouse tracking: one Up/Down per line, honoring DECCKM.
 * Mirrors what xterm.js itself sends for a mouse wheel in that situation.
 */
export function altScrollSequence(lines: number, appCursor: boolean): string {
  if (!Number.isFinite(lines) || lines === 0) return '';
  const seq = `\x1b${appCursor ? 'O' : '['}${lines < 0 ? 'A' : 'B'}`;
  return seq.repeat(Math.min(Math.abs(Math.trunc(lines)), 50));
}

export interface ScrollPosition {
  atTop: boolean;
  atBottom: boolean;
}

/** Scrollback position from `buffer.active.viewportY` / `baseY`. */
export function scrollPosition(viewportY: number, baseY: number): ScrollPosition {
  return { atTop: viewportY <= 0, atBottom: viewportY >= baseY };
}

export const FONT_MIN = 9;
export const FONT_MAX = 20;
export const DEFAULT_TOUCH_FONT = 12;
const FONT_STORAGE_KEY = 'mahcode:terminal-font-size-touch';

export function clampFontSize(size: number): number {
  if (!Number.isFinite(size)) return DEFAULT_TOUCH_FONT;
  return Math.min(FONT_MAX, Math.max(FONT_MIN, Math.round(size)));
}

/** Font size for a pinch that started at `startSize` and is now at `scale`. */
export function pinchFontSize(startSize: number, scale: number): number {
  if (!(scale > 0)) return clampFontSize(startSize);
  return clampFontSize(startSize * scale);
}

export function loadTouchFontSize(): number {
  try {
    const raw = window.localStorage.getItem(FONT_STORAGE_KEY);
    return raw ? clampFontSize(Number(raw)) : DEFAULT_TOUCH_FONT;
  } catch {
    return DEFAULT_TOUCH_FONT;
  }
}

export function saveTouchFontSize(size: number): void {
  try {
    window.localStorage.setItem(FONT_STORAGE_KEY, String(clampFontSize(size)));
  } catch {
    // Storage unavailable (private mode / quota): the size just won't persist.
  }
}

/**
 * True when the visual viewport is much shorter than the tallest one seen at
 * this width, i.e. the on-screen keyboard is up (iOS shrinks only the visual
 * viewport; Android with `resizes-content` shrinks the window too).
 */
export function isKeyboardOpen(viewportHeight: number, baselineHeight: number): boolean {
  return baselineHeight > 0 && baselineHeight - viewportHeight > Math.max(120, baselineHeight * 0.2);
}

/** Visible screen text with trailing whitespace and blank trailing rows removed. */
export function screenText(lines: readonly string[]): string {
  const trimmed = lines.map((l) => l.replace(/\s+$/, ''));
  while (trimmed.length > 0 && trimmed[trimmed.length - 1] === '') trimmed.pop();
  return trimmed.join('\n');
}
