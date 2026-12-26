/**
 * The character's motion, made in code: which way each bone and face shape
 * should be at a moment. No three.js; the viewer eases towards these.
 *
 * Bone angles use the VRM 1.0 normalized axes; the viewer converts for 0.x.
 */
import type { BotAvatarMood } from '../../bots/botAnimatedAvatars';

export interface MotionInput {
  /** Seconds since the character appeared. */
  time: number;
  mood: BotAvatarMood;
  /** Seconds since the mood began. */
  moodAge: number;
  talking: boolean;
  /** Picked up by the pointer. */
  held: boolean;
  /** Seconds since being dropped or clicked; large when long ago. */
  sinceDrop: number;
  sinceClick: number;
  /** Where the pointer is, seen from the head: -1..1, y up. */
  lookX: number;
  lookY: number;
  /** A mostly still character (`prefers-reduced-motion`). */
  still: boolean;
}

export type Angles = [number, number, number];

export interface Pose {
  bones: Record<string, Angles>;
  faces: Record<string, number>;
  /** Vertical offset of the whole body, in metres. */
  lift: number;
}

export const POSED_BONES = [
  'spine', 'chest', 'neck', 'head',
  'leftUpperArm', 'leftLowerArm', 'leftHand',
  'rightUpperArm', 'rightLowerArm', 'rightHand',
  'leftUpperLeg', 'leftLowerLeg', 'rightUpperLeg', 'rightLowerLeg',
] as const;

export const FACES = ['happy', 'relaxed', 'sad', 'surprised', 'aa', 'ih', 'ou', 'ee', 'oh', 'blink'] as const;

/** Arms hang relaxed from the T pose, leaving room for sleeves and skirt. */
const ARM_DOWN = 1.22;
const CLICK_SECONDS = 1.6;
const DROP_SECONDS = 1.2;
const WAVE_SECONDS = 2.6;

const clamp = (v: number, lo: number, hi: number) => Math.min(Math.max(v, lo), hi);

/** 0 → 1 → 0 over a blink, every few seconds. */
export function blinkAt(time: number): number {
  // Uneven but repeatable gaps: the phase drifts with a slow second wave.
  const phase = (time + 1.3 * Math.sin(time * 0.37)) % 3.7;
  return phase < 0.14 ? Math.sin((phase / 0.14) * Math.PI) : 0;
}

export function poseAt(input: MotionInput): Pose {
  const { time: t, mood, still } = input;
  const move = still ? 0 : 1;
  const breathe = Math.sin(t * (mood === 'sleepy' ? 1.2 : 1.9)) * move;
  const sway = Math.sin(t * 0.7) * move;
  const headY = clamp(input.lookX * 0.32, -0.3, 0.3) * move;
  const headX = clamp(-input.lookY * 0.18, -0.16, 0.16) * move;

  const bones: Pose['bones'] = {
    spine: [breathe * 0.015, sway * 0.035, sway * 0.018],
    chest: [breathe * 0.022, 0, -sway * 0.008],
    neck: [headX * 0.4, headY * 0.4, 0],
    head: [headX * 0.6 + breathe * 0.012, headY * 0.6 + sway * 0.03, sway * 0.035],
    leftUpperArm: [-0.08, -0.06, -ARM_DOWN - breathe * 0.02],
    leftLowerArm: [0, -0.42, -0.04],
    leftHand: [0, 0, 0.04],
    rightUpperArm: [-0.08, 0.06, ARM_DOWN + breathe * 0.02],
    rightLowerArm: [0, 0.42, 0.04],
    rightHand: [0, 0, -0.04],
    leftUpperLeg: [0, 0, -0.015 * sway],
    leftLowerLeg: [0.02 * Math.max(0, sway), 0, 0],
    rightUpperLeg: [0, 0, -0.015 * sway],
    rightLowerLeg: [0.02 * Math.max(0, -sway), 0, 0],
  };
  const faces: Pose['faces'] = { relaxed: 0.25, blink: blinkAt(t) };
  let lift = 0;

  if (mood === 'thinking') {
    const ponder = Math.sin(t * 1.1) * move;
    bones.spine = [0.02, -0.05, 0.025 * ponder];
    bones.head = [-0.08 + ponder * 0.03, 0.14, 0.13 + ponder * 0.035];
    bones.rightUpperArm = [-0.5, 0.42, 0.95];
    bones.rightLowerArm = [0, 2.1, 0];
    bones.rightHand = [0, 0, -0.2];
    bones.leftLowerArm = [0, -0.5, 0.05];
    faces.relaxed = 0;
    faces.ou = 0.18;
  } else if (mood === 'question') {
    bones.head = [-0.02 + headX * 0.5, headY * 0.5, 0.2];
    bones.rightUpperArm = [-0.25, 0.3, 0.75];
    bones.rightLowerArm = [0, 1.7, -0.2];
    faces.relaxed = 0;
    faces.surprised = 0.5;
    faces.oh = 0.2;
  } else if (mood === 'happy') {
    faces.relaxed = 0;
    faces.happy = 0.8;
    faces.blink = 0;
    bones.head = [headX - 0.04, headY, -0.08 + Math.sin(t * 2.2) * 0.05 * move];
    if (input.moodAge < WAVE_SECONDS && !still) {
      const wave = Math.sin(t * 8);
      bones.rightUpperArm = [-0.15, 0.25, -0.15];
      bones.rightLowerArm = [0, 0.35, -1.5 + wave * 0.32];
      bones.rightHand = [0, 0, wave * 0.2];
      lift = Math.abs(Math.sin(t * 5)) * 0.015;
    }
  } else if (mood === 'sleepy') {
    const nod = Math.sin(t * 0.6) * move;
    bones.head = [0.22 + nod * 0.06, 0.02, 0.12];
    bones.spine = [0.05 + breathe * 0.02, 0, 0.02 * nod];
    faces.relaxed = 0.4;
    faces.blink = 0.95;
  }

  if (input.talking && !input.held) {
    // Uneven mouth shapes, closing now and then.
    const open = clamp(Math.sin(t * 17) * 0.55 + Math.sin(t * 7.3) * 0.45, 0, 1);
    const shapes = ['aa', 'ih', 'ou', 'ee', 'oh'];
    faces.ou = 0;
    faces.oh = 0;
    faces[shapes[Math.floor(t * 6.5) % shapes.length]!] = open * 0.75;
  }

  if (input.sinceClick < CLICK_SECONDS) {
    const fade = 1 - input.sinceClick / CLICK_SECONDS;
    faces.happy = Math.max(faces.happy ?? 0, Math.min(1, fade * 2));
    faces.surprised = 0;
    faces.oh = 0;
    faces.blink = 0;
    bones.head = [-0.05, headY, 0.2 * Math.sin(fade * Math.PI)];
    lift = still ? 0 : Math.max(0, Math.sin(input.sinceClick * 9)) * 0.04 * fade;
  }

  if (input.held) {
    const kick = Math.sin(t * 7) * move;
    bones.head = [-0.08, headY * 0.5, kick * 0.06];
    // Elbows out, hands up in front: "whoa!", never a straight T.
    bones.leftUpperArm = [-0.35, -0.3, -0.7 - kick * 0.12];
    bones.rightUpperArm = [-0.35, 0.3, 0.7 - kick * 0.12];
    bones.leftLowerArm = [0, -1.3 - kick * 0.2, 0.25];
    bones.rightLowerArm = [0, 1.3 - kick * 0.2, -0.25];
    bones.leftUpperLeg = [-0.25 - kick * 0.18, 0, -0.04];
    bones.leftLowerLeg = [0.45 + kick * 0.15, 0, 0];
    bones.rightUpperLeg = [-0.25 + kick * 0.18, 0, 0.04];
    bones.rightLowerLeg = [0.45 - kick * 0.15, 0, 0];
    faces.relaxed = 0;
    faces.happy = 0;
    faces.surprised = 0.75;
    faces.oh = 0.35;
    faces.blink = 0;
  } else if (input.sinceDrop < DROP_SECONDS) {
    // Landing: a soft knee bend, then a smile.
    const fade = 1 - input.sinceDrop / DROP_SECONDS;
    const dip = still ? 0 : Math.max(0, Math.sin(input.sinceDrop * 8)) * fade;
    bones.leftUpperLeg = [-0.3 * dip, 0, 0];
    bones.rightUpperLeg = [-0.3 * dip, 0, 0];
    bones.leftLowerLeg = [0.55 * dip, 0, 0];
    bones.rightLowerLeg = [0.55 * dip, 0, 0];
    lift -= 0.035 * dip;
    faces.happy = fade;
    faces.blink = 0;
  }

  return { bones, faces, lift };
}
