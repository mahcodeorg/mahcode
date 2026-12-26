import { readFileSync } from 'node:fs';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { BotAvatar } from './BotAvatar';
import {
  BotAvatarPicker,
  botAvatarFilterOptions,
  filterBotAvatarItems,
} from './BotAvatarPicker';
import {
  BOT_ANIMATED_AVATARS,
  BOT_BACKDROP_AVATARS,
  BOT_FLAT_ICON_AVATARS,
} from './botVisuals';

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

  it('renders static flat icons and backdrops with zero animation and compacting support', () => {
    const iconHtml = renderToStaticMarkup(
      <BotAvatar icon="icon:terminal" sizeClass="h-10 w-10" roundedClass="rounded-lg" alt="Terminal icon" />,
    );
    expect(iconHtml).toContain('data-bot-avatar-kind="icon"');
    expect(iconHtml).toContain('data-bot-animate="false"');
    expect(iconHtml).toContain('h-10 w-10');
    expect(iconHtml).toContain('rounded-lg');
    expect(iconHtml).toContain('aria-label="Terminal icon"');
    expect(iconHtml).not.toContain('bot-avatar-sprite');

    const iconCompacting = renderToStaticMarkup(
      <BotAvatar icon="icon:sparkles" sizeClass="h-12 w-12" compacting />,
    );
    expect(iconCompacting).toContain('data-bot-compacting="true"');
    expect(iconCompacting).toContain('data-bot-avatar-kind="icon"');
    expect(iconCompacting).toContain('h-full w-full');

    const backdropHtml = renderToStaticMarkup(
      <BotAvatar icon="backdrop:aurora" sizeClass="h-12 w-12" alt="Aurora backdrop" />,
    );
    expect(backdropHtml).toContain('data-bot-avatar-kind="backdrop"');
    expect(backdropHtml).toContain('data-bot-animate="false"');
    expect(backdropHtml).toContain('aria-label="Aurora backdrop"');
    expect(backdropHtml).not.toContain('bot-avatar-sprite');

    const backdropCompacting = renderToStaticMarkup(
      <BotAvatar icon="backdrop:ocean" sizeClass="h-12 w-12" compacting />,
    );
    expect(backdropCompacting).toContain('data-bot-compacting="true"');
    expect(backdropCompacting).toContain('data-bot-avatar-kind="backdrop"');
  });

  it('matches mood selector specificity in prefers-reduced-motion rule', () => {
    const css = readFileSync(new URL('./BotAvatar.css', import.meta.url), 'utf8');
    expect(css).toMatch(
      /@media\s*\(prefers-reduced-motion:\s*reduce\)\s*\{[^}]*\.bot-avatar-animated\[data-bot-animate='true'\]\[data-bot-mood\]\s+\.bot-avatar-sprite/,
    );
  });
});

describe('BotAvatarPicker categorized browser', () => {
  it('shows category filter pills with item counts, renders calm previews, and selects retired id resolutions', () => {
    const html = renderToStaticMarkup(
      <BotAvatarPicker value="avatar:3" onChange={() => undefined} />,
    );

    expect(html).toContain('role="tablist"');
    expect(html).toContain('aria-label="Avatar categories"');
    expect(html).toContain('All');
    expect(html).toContain('Robots');
    expect(html).toContain('Animals');
    expect(html).toContain('Flat Icons');
    expect(html).toContain('Backdrops');
    expect(html).not.toContain('3D');
    expect(html).not.toContain('(animated)');
    expect(html).toContain('Sky Sphere');
    expect(html).toContain('grid-cols-[repeat(auto-fill,minmax(72px,1fr))]');
    expect(html).toContain('bot-avatar-host');
    // Calm browsing: animated tiles inside the picker disable animation.
    expect(html).not.toContain('data-bot-animate="true"');

    const totalCount =
      BOT_ANIMATED_AVATARS.length +
      BOT_FLAT_ICON_AVATARS.length +
      BOT_BACKDROP_AVATARS.length;
    const radioMatches = html.match(/role="radio"/g) ?? [];
    expect(radioMatches.length).toBe(totalCount);

    for (const robot of BOT_ANIMATED_AVATARS) {
      expect(html).toContain(`aria-label="${robot.label}"`);
      expect(html).toContain(`title="${robot.label}"`);
    }

    expect(html).toMatch(/aria-checked="true"[^>]*aria-label="Sky Sphere"/);
  });

  it('filters items accurately across all categories and hides 3D unless requested', () => {
    const baseOptions = botAvatarFilterOptions(false);
    expect(baseOptions.map((o) => o.id)).toEqual(['all', 'robot', 'animal', 'icon', 'backdrop']);

    const threeDOptions = botAvatarFilterOptions(true);
    expect(threeDOptions.map((o) => o.id)).toEqual(['all', 'robot', 'animal', 'icon', 'backdrop', '3d']);

    expect(filterBotAvatarItems('robot', false).every((i) => i.category === 'robot')).toBe(true);
    expect(filterBotAvatarItems('animal', false).every((i) => i.category === 'animal')).toBe(true);
    expect(filterBotAvatarItems('icon', false)).toHaveLength(BOT_FLAT_ICON_AVATARS.length);
    expect(filterBotAvatarItems('backdrop', false)).toHaveLength(BOT_BACKDROP_AVATARS.length);
    expect(filterBotAvatarItems('3d', false)).toHaveLength(0);
    expect(filterBotAvatarItems('3d', true).length).toBeGreaterThan(0);
  });

  it('supports defaultCategory filtering in SSR output', () => {
    const iconsOnly = renderToStaticMarkup(
      <BotAvatarPicker value="icon:terminal" defaultCategory="icon" onChange={() => undefined} />,
    );
    expect(iconsOnly.match(/role="radio"/g)?.length).toBe(BOT_FLAT_ICON_AVATARS.length);
    expect(iconsOnly).toMatch(/aria-checked="true"[^>]*aria-label="Terminal"/);
    expect(iconsOnly).not.toContain('aria-label="Lavender Antenna"');

    const backdropsOnly = renderToStaticMarkup(
      <BotAvatarPicker value="backdrop:aurora" defaultCategory="backdrop" onChange={() => undefined} />,
    );
    expect(backdropsOnly.match(/role="radio"/g)?.length).toBe(BOT_BACKDROP_AVATARS.length);
    expect(backdropsOnly).toMatch(/aria-checked="true"[^>]*aria-label="Aurora"/);
  });
});
