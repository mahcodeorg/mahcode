import { readFileSync } from 'node:fs';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { BotAvatar } from './BotAvatar';
import { BotAvatarPicker } from './BotAvatarPicker';
import { BOT_ANIMATED_AVATARS } from './botVisuals';

describe('BotAvatar animated robot markup', () => {
  it('resolves retired static ids to animated robot avatars', () => {
    const html = renderToStaticMarkup(<BotAvatar icon="avatar:3" alt="Sky Sphere" />);
    expect(html).toContain('bot-avatar-animated');
    expect(html).toContain('bot-avatar-sprite');
    expect(html).toContain('sky-sphere.webp');
    expect(html).toContain('background-size:600% 100%');
    expect(html).toContain('data-bot-mood="idle"');
    expect(html).toContain('data-bot-animate="true"');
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

  it('keeps sizeClass on the compacting wrapper with h-full w-full on the inner tile for retired and current ids', () => {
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

describe('BotAvatarPicker robot list', () => {
  it('shows exactly the animated robots with no pack tabs, robot names without (animated), and selects retired id resolutions', () => {
    const html = renderToStaticMarkup(
      <BotAvatarPicker value="avatar:3" onChange={() => undefined} />,
    );

    expect(html).not.toContain('role="tablist"');
    expect(html).not.toContain('(animated)');
    expect(html).toContain('Sky Sphere');
    expect(html).toContain('grid-cols-[repeat(auto-fill,minmax(72px,1fr))]');
    expect(html).toContain('bot-avatar-host');

    const radioMatches = html.match(/role="radio"/g) ?? [];
    expect(radioMatches.length).toBe(BOT_ANIMATED_AVATARS.length);

    for (const robot of BOT_ANIMATED_AVATARS) {
      expect(html).toContain(`aria-label="${robot.label}"`);
      expect(html).toContain(`title="${robot.label}"`);
    }

    expect(html).toMatch(/aria-checked="true"[^>]*aria-label="Sky Sphere"/);
  });
});
