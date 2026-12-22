import { readFileSync } from 'node:fs';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { BotAvatar } from './BotAvatar';
import { BotAvatarPicker } from './BotAvatarPicker';

describe('BotAvatar animated vs static markup', () => {
  it('renders static avatars without animated sprite wrapper or mood attribute', () => {
    const html = renderToStaticMarkup(<BotAvatar icon="avatar:3" alt="Static bot" />);
    expect(html).not.toContain('bot-avatar-animated');
    expect(html).not.toContain('bot-avatar-sprite');
    expect(html).not.toContain('data-bot-mood');
    expect(html).toContain('background-size:1000% 1000%');
  });

  it('renders animated avatars with inner sprite, mood frame, and deterministic negative delay', () => {
    const first = renderToStaticMarkup(
      <BotAvatar icon="avatar:200" mood="thinking" alt="Lavender Antenna" />,
    );
    expect(first).toContain('bot-avatar-animated');
    expect(first).toContain('bot-avatar-sprite');
    expect(first).toContain('data-bot-mood="thinking"');
    expect(first).toContain('data-bot-animate="true"');
    expect(first).toContain('background-size:600% 100%');
    expect(first).toContain('background-position:40% 0%');
    expect(first).toContain('--bot-anim-delay:0s');

    const second = renderToStaticMarkup(
      <BotAvatar icon="avatar:201" mood="happy" alt="Mint Cube" />,
    );
    expect(second).toContain('data-bot-mood="happy"');
    expect(second).toContain('background-position:60% 0%');
    expect(second).toContain('--bot-anim-delay:-0.47s');
    expect(renderToStaticMarkup(<BotAvatar icon="avatar:201" mood="happy" />)).toBe(
      renderToStaticMarkup(<BotAvatar icon="avatar:201" mood="happy" />),
    );
  });

  it('disables animation while preserving expression frame when animate={false}', () => {
    const html = renderToStaticMarkup(
      <BotAvatar icon="avatar:202" mood="question" animate={false} />,
    );
    expect(html).toContain('data-bot-mood="question"');
    expect(html).toContain('data-bot-animate="false"');
    expect(html).toContain('background-position:80% 0%');
  });

  it('layers compacting overlay above the animated sprite', () => {
    const html = renderToStaticMarkup(
      <BotAvatar icon="avatar:200" mood="sleepy" compacting />,
    );
    expect(html).toContain('data-bot-compacting="true"');
    expect(html).toContain('data-bot-mood="sleepy"');
    expect(html).toContain('background-position:100% 0%');
    expect(html).toContain('z-10 animate-pulse bg-accent/20');
  });

  it('keeps sizeClass on the compacting wrapper with h-full w-full on the inner tile for static and animated avatars', () => {
    for (const icon of ['avatar:3', 'avatar:201']) {
      const html = renderToStaticMarkup(
        <BotAvatar icon={icon} sizeClass="h-12 w-12" compacting />,
      );
      expect(html).toMatch(
        /^<div class="relative inline-flex shrink-0 h-12 w-12" data-bot-compacting="true"/,
      );
      expect(html).toContain('h-full w-full');
    }
  });

  it('matches mood selector specificity in prefers-reduced-motion rule', () => {
    const css = readFileSync(new URL('./BotAvatar.css', import.meta.url), 'utf8');
    expect(css).toMatch(
      /@media\s*\(prefers-reduced-motion:\s*reduce\)\s*\{[^}]*\.bot-avatar-animated\[data-bot-animate='true'\]\[data-bot-mood\]\s+\.bot-avatar-sprite/,
    );
  });
});

describe('BotAvatarPicker animated pack and ordering', () => {
  it('places Animated tab right after All, puts animated tiles first in All, and uses robot labels', () => {
    const html = renderToStaticMarkup(
      <BotAvatarPicker value="avatar:201" onChange={() => undefined} />,
    );

    expect(html).toContain('#202 / 211');
    const allPos = html.indexOf('>All<');
    const animPos = html.indexOf('>Animated<');
    const robotsPos = html.indexOf('>Robots<');
    const cyberPos = html.indexOf('>Cyber<');
    expect(allPos).toBeGreaterThan(-1);
    expect(animPos).toBeGreaterThan(allPos);
    expect(robotsPos).toBeGreaterThan(animPos);
    expect(cyberPos).toBeGreaterThan(robotsPos);

    const firstAnimatedPos = html.indexOf('aria-label="Lavender Antenna (animated)"');
    const mintCubePos = html.indexOf('aria-label="Mint Cube (animated)"');
    const firstStaticPos = html.indexOf('aria-label="Avatar #1"');
    expect(firstAnimatedPos).toBeGreaterThan(-1);
    expect(mintCubePos).toBeGreaterThan(firstAnimatedPos);
    expect(firstStaticPos).toBeGreaterThan(mintCubePos);
    expect(html).toContain('title="Mint Cube (animated)"');
    expect(html).toContain('bot-avatar-host');
  });
});
