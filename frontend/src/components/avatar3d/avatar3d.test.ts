import { describe, expect, it } from 'vitest';
import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { BotAvatarPicker } from '../bots/BotAvatarPicker';
import { resolveBotAvatar } from '../bots/botAnimatedAvatars';
import { characterOfIcon, CHARACTERS_3D } from './catalog';
import { characterMood, type CharacterSignals } from './mood';
import { clampSpot, placeCharacter, type ChatArea } from './placement';
import { silhouetteClip } from './silhouette';
import { blinkAt, poseAt, type MotionInput } from './viewer/motion';

const area = (width: number, extra: Partial<ChatArea> = {}): ChatArea => ({ width, height: 800, composer: 110, inset: 0, ...extra });

describe('3D character catalog', () => {
  it('has Miku with a picture and credit', () => {
    const miku = CHARACTERS_3D.find((c) => c.id === 'miku')!;
    expect(miku.portrait).toContain('miku');
    expect(miku.authorName).toBe('Zero');
    expect(miku.sourceUrl).toMatch(/^https:\/\/hub\.vroid\.com\//);
  });

  it('shows the picture wherever the avatar is small, and leaves other icons alone', () => {
    expect(resolveBotAvatar('3d:miku').id).toBe('3d:miku');
    expect(resolveBotAvatar('3d:miku').label).toBe('Miku');
    expect(resolveBotAvatar('avatar:202').slug).toBe('coral-cat');
    // Unknown characters fall back like any unknown icon.
    expect(resolveBotAvatar('3d:nobody').id).toBe('avatar:200');
    expect(characterOfIcon('miku')).toBeNull();
  });

  it('offers 3D characters only when the picker is asked to', () => {
    const render = (threeD: boolean, value = 'avatar:200') =>
      renderToStaticMarkup(createElement(BotAvatarPicker, { value, onChange: () => undefined, threeD }));
    expect(render(false)).not.toContain('3D');
    const html = render(true, '3d:miku');
    expect(html).toContain('3D characters');
    expect(html).toContain('by Zero');
    expect(html).toContain('aria-checked="true" aria-label="Miku, 3D character by Zero"');
    // No robot is marked as chosen beside it.
    expect(html.match(/aria-checked="true"/g)).toHaveLength(1);
  });
});

describe('placement', () => {
  it('stands on the composer line in the free space of a wide window', () => {
    const p = placeCharacter(area(1500), 'medium', null)!;
    expect(p).toMatchObject({ width: 198, height: 300 });
    expect(p.spot.bottom).toBe(110);
    // Right of the centred 736px content.
    expect(1500 - p.spot.right - p.width).toBeGreaterThanOrEqual((1500 + 736) / 2);
  });

  it('shrinks to the free space beside the column', () => {
    const p = placeCharacter(area(1060), 'medium', null)!;
    const contentRight = (1060 + 736) / 2;
    expect(p.width).toBe(1060 - 4 - contentRight);
    expect(1060 - p.spot.right - p.width).toBe(contentRight);
  });

  it('overlaps the column rather than shrink below 130px', () => {
    for (const width of [600, 800, 950]) {
      const p = placeCharacter(area(width), 'medium', null)!;
      expect(p.width, `width ${width}`).toBe(130);
      expect(p.spot.right, `width ${width}`).toBe(4);
    }
  });

  it('keeps clear of the overview panel', () => {
    const p = placeCharacter(area(1400, { inset: 340 }), 'medium', null)!;
    expect(p.spot.right).toBeGreaterThanOrEqual(340);
  });

  it('shrinks in small windows and steps aside when there is no room', () => {
    expect(placeCharacter(area(520), 'medium', null)!.height).toBeLessThan(300);
    expect(placeCharacter(area(420), 'medium', null)).toBeNull();
    expect(placeCharacter(area(1000, { height: 320 }), 'large', null)!.height).toBeLessThanOrEqual(206);
  });

  it('brings a remembered spot back into view', () => {
    const p = placeCharacter(area(800), 'medium', { right: 2000, bottom: -50 })!;
    expect(p.spot).toEqual({ right: 800 - 198, bottom: 0 });
    expect(clampSpot({ right: 10.4, bottom: 900 }, area(800), 198, 300)).toEqual({ right: 10, bottom: 500 });
  });
});

describe('mood', () => {
  const calm: CharacterSignals = { running: false, compacting: false, asking: false, newReply: false, waitingOn: 0 };
  it.each([
    [{}, 'idle'],
    [{ running: true }, 'thinking'],
    [{ asking: true, running: true }, 'question'],
    [{ newReply: true }, 'happy'],
    [{ compacting: true, running: true }, 'sleepy'],
    [{ waitingOn: 2 }, 'sleepy'],
  ] as const)('%o is %s', (signals, mood) => {
    expect(characterMood({ ...calm, ...signals })).toBe(mood);
  });
});

describe('motion', () => {
  const input: MotionInput = {
    time: 1, mood: 'idle', moodAge: 10, talking: false, held: false,
    sinceDrop: 100, sinceClick: 100, lookX: 0, lookY: 0, still: false,
  };

  it('never stands in the T pose', () => {
    for (const mood of ['idle', 'thinking', 'happy', 'question', 'sleepy'] as const) {
      for (const held of [false, true]) {
        expect(Math.abs(poseAt({ ...input, mood, held }).bones.leftUpperArm![2])).toBeGreaterThan(0.4);
      }
    }
  });

  it('breathes and follows the pointer, unless motion is reduced', () => {
    const at = (time: number, still: boolean) => poseAt({ ...input, time, still, lookX: 1 }).bones;
    expect(at(1, false)).not.toEqual(at(2, false));
    expect(JSON.stringify(at(1, true))).toBe(JSON.stringify(at(2, true)));
    expect(at(1, false).head![1]).toBeGreaterThan(0.1);
  });

  it('opens its mouth only while talking', () => {
    const open = (talking: boolean) =>
      Math.max(
        ...Array.from({ length: 40 }, (_, i) => {
          const faces = poseAt({ ...input, time: i / 20, talking }).faces;
          return Math.max(...['aa', 'ih', 'ou', 'ee', 'oh'].map((v) => faces[v] ?? 0));
        }),
      );
    expect(open(true)).toBeGreaterThan(0.3);
    expect(open(false)).toBe(0);
  });

  it('blinks now and then', () => {
    const closed = Array.from({ length: 600 }, (_, i) => blinkAt(i / 30)).filter((v) => v > 0.5).length;
    expect(closed).toBeGreaterThan(3);
    expect(closed).toBeLessThan(60);
  });
});

describe('outline', () => {
  it('wraps only what was drawn', () => {
    const clip = silhouetteClip(100, 100, (x, y) => (x >= 40 && x < 60 && y >= 50 ? 255 : 0), 10, 0)!;
    expect(clip).toMatch(/^polygon\(40% 50%/);
    expect(clip).not.toContain(' 0%');
    expect(silhouetteClip(10, 10, () => 0)).toBeNull();
  });
});

