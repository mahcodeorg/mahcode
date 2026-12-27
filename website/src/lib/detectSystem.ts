import type { LinuxChoiceId } from '../content/downloadLinks';

export type System = 'mac' | 'windows' | 'linux';

export interface Visitor {
  userAgent: string;
  /** navigator.userAgentData, where the browser has it. */
  platform?: string;
  mobile?: boolean;
  touchPoints: number;
  /** The main pointer is a finger. */
  coarsePointer: boolean;
}

export interface Detected {
  /** null: a phone, a tablet or something we don't know. */
  system: System | null;
  /** Only when the browser names it. */
  distro: LinuxChoiceId | null;
}

const UNKNOWN: Detected = { system: null, distro: null };

function found(system: System, distro: LinuxChoiceId | null = null): Detected {
  return { system, distro };
}

export function detectSystem({ userAgent, platform, mobile, touchPoints, coarsePointer }: Visitor): Detected {
  if (mobile || /Android|iPhone|iPad|iPod|Mobile|CrOS/.test(userAgent)) return UNKNOWN;
  // userAgentData's answer wins; an empty one falls back to the user agent.
  const name = platform || userAgent;
  // An iPad asks for desktop sites with a Macintosh user agent.
  if (/mac ?os|Macintosh/i.test(name)) return touchPoints > 1 ? UNKNOWN : found('mac');
  if (/^Windows|Windows NT/.test(name)) return found('windows');
  // An Android tablet asking for the desktop site says it is Linux. A touch
  // laptop still has a mouse or trackpad as its main pointer.
  if (!/^Linux|X11.*Linux/.test(name) || coarsePointer) return UNKNOWN;
  if (/Ubuntu|Debian/.test(userAgent)) return found('linux', 'debian');
  if (/Fedora/.test(userAgent)) return found('linux', 'fedora');
  return found('linux');
}

export function detectVisitor(): Detected {
  const { userAgentData } = navigator as Navigator & {
    userAgentData?: { platform?: string; mobile?: boolean };
  };
  return detectSystem({
    userAgent: navigator.userAgent,
    platform: userAgentData?.platform,
    mobile: userAgentData?.mobile,
    touchPoints: navigator.maxTouchPoints,
    coarsePointer: window.matchMedia('(pointer: coarse)').matches,
  });
}
