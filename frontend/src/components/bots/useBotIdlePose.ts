import { useEffect, useRef, useState } from 'react';
import type { BotAvatarMood } from './botAnimatedAvatars';

export type BotIdlePose = Exclude<BotAvatarMood, 'idle'>;

export const BOT_IDLE_POSES: readonly BotIdlePose[] = ['thinking', 'happy', 'question', 'sleepy'];

/** Quiet time on the idle face before the next glance, in ms. */
export const IDLE_POSE_WAIT_MS = { min: 6000, max: 15000 } as const;
/** How long a glance stays on screen, in ms. */
export const IDLE_POSE_HOLD_MS = { min: 1000, max: 2500 } as const;

const REDUCED_MOTION_QUERY = '(prefers-reduced-motion: reduce)';

/** A duration within `range`; `random` is in `[0, 1)`. */
export function idlePoseDuration(range: { min: number; max: number }, random: number): number {
  return Math.round(range.min + random * (range.max - range.min));
}

/** A random pose other than `previous`; `random` is in `[0, 1)`. */
export function pickIdlePose(previous: BotIdlePose | null, random: number): BotIdlePose {
  const choices = BOT_IDLE_POSES.filter((pose) => pose !== previous);
  return choices[Math.floor(random * choices.length)]!;
}

/**
 * The pose an idle avatar is glancing at right now, or `null` for the idle face.
 * Runs no timers while disabled, under reduced motion, or on a hidden page.
 */
export function useBotIdlePose(enabled: boolean): BotIdlePose | null {
  const [pose, setPose] = useState<BotIdlePose | null>(null);
  const previous = useRef<BotIdlePose | null>(null);

  useEffect(() => {
    if (!enabled) return;
    const reducedMotion = window.matchMedia?.(REDUCED_MOTION_QUERY);
    let timer: ReturnType<typeof setTimeout> | undefined;

    const rest = () => {
      timer = setTimeout(glance, idlePoseDuration(IDLE_POSE_WAIT_MS, Math.random()));
    };
    const glance = () => {
      const next = pickIdlePose(previous.current, Math.random());
      previous.current = next;
      setPose(next);
      timer = setTimeout(() => {
        setPose(null);
        rest();
      }, idlePoseDuration(IDLE_POSE_HOLD_MS, Math.random()));
    };
    const stop = () => {
      clearTimeout(timer);
      setPose(null);
    };
    const restart = () => {
      stop();
      if (document.visibilityState !== 'hidden' && !reducedMotion?.matches) rest();
    };

    restart();
    document.addEventListener('visibilitychange', restart);
    reducedMotion?.addEventListener('change', restart);
    return () => {
      document.removeEventListener('visibilitychange', restart);
      reducedMotion?.removeEventListener('change', restart);
      stop();
    };
  }, [enabled]);

  return enabled ? pose : null;
}
