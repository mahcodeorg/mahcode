import { describe, expect, it } from 'vitest';
import {
  BOT_ANIMATED_AVATARS,
  BOT_AVATAR_FIRST_ID,
  BOT_BACKDROP_AVATARS,
  BOT_FLAT_ICON_AVATARS,
  RETIRED_AVATAR_SPREAD,
  botActivityBorderClass,
  botActivityState,
  botAvatarMood,
  botAvatarNotice,
  botStatusDot,
  botStatusLabel,
  countRunningManagedSessions,
  findBackdropAvatar,
  findFlatIconAvatar,
  isStaticBotAvatar,
  resolveBotAvatar,
  resolveBotAvatarDisplay,
} from './botVisuals';

describe('botVisuals avatar resolution', () => {
  it('exposes append-only animated avatar list and fixed retired spread constants', () => {
    expect(BOT_AVATAR_FIRST_ID).toBe(200);
    expect(RETIRED_AVATAR_SPREAD).toBe(11);
    expect(BOT_ANIMATED_AVATARS.map((a) => a.slug)).toEqual([
      'lavender-antenna',
      'mint-cube',
      'coral-cat',
      'sky-sphere',
      'amber-industrial',
      'emerald-frog',
      'rose-bunny',
      'midnight-owl',
      'tangerine-tv',
      'pearl-minimal',
      'teal-astronaut',
      'arctic-fox',
      'red-panda',
      'shiba',
      'otter',
      'penguin',
      'tabby-kitten',
      'koala',
      'axolotl',
      'baby-dragon',
      'snow-owl',
      'panda-pod',
      'koi-diver',
      'bumble',
      'cosmic-violet',
      'retro-gameboy',
      'ladybird',
      'capybara',
      'hedgehog',
      'seal-pup',
      'raccoon',
      'quokka',
      'highland-calf',
      'hamster',
      'sloth',
      'deer-fawn',
      'white-wolf',
      'alpaca',
      'chameleon',
      'copper-lantern',
      'toucan',
      'sea-turtle',
      'moss-bot',
      'fruit-bat',
      'sakura-bot',
      'cassette-bot',
      'pufferfish',
      'matcha-cup',
      'sugar-glider',
      'cloud-bot',
      'boba-bot',
      'clockwork-bot',
      'prism-bot',
      'samurai-bot',
      'vinyl-bot',
      'terrarium-bot',
      'astro-cat-bot',
      'arcade-bot',
    ]);
    expect(BOT_ANIMATED_AVATARS).toHaveLength(58);
    for (const avatar of BOT_ANIMATED_AVATARS) {
      expect(['robot', 'animal']).toContain(avatar.category);
    }
    const robotCount = BOT_ANIMATED_AVATARS.filter((a) => a.category === 'robot').length;
    const animalCount = BOT_ANIMATED_AVATARS.filter((a) => a.category === 'animal').length;
    expect(robotCount).toBe(31);
    expect(animalCount).toBe(27);
  });

  it('exposes curated static flat icons and backdrops with display metadata helpers', () => {
    expect(BOT_FLAT_ICON_AVATARS.length).toBeGreaterThanOrEqual(24);
    expect(BOT_BACKDROP_AVATARS.length).toBeGreaterThanOrEqual(14);

    const terminal = findFlatIconAvatar('icon:terminal');
    expect(terminal?.label).toBe('Terminal');
    expect(findFlatIconAvatar('icon:does-not-exist')).toBeNull();
    expect(findFlatIconAvatar('avatar:200')).toBeNull();

    const aurora = findBackdropAvatar('backdrop:aurora');
    expect(aurora?.label).toBe('Aurora');
    expect(findBackdropAvatar('backdrop:does-not-exist')).toBeNull();

    expect(isStaticBotAvatar('icon:terminal')).toBe(true);
    expect(isStaticBotAvatar('backdrop:aurora')).toBe(true);
    expect(isStaticBotAvatar('avatar:200')).toBe(false);
    expect(isStaticBotAvatar('3d:miku')).toBe(false);

    expect(resolveBotAvatarDisplay('icon:terminal')).toEqual({
      id: 'icon:terminal',
      label: 'Terminal',
      category: 'icon',
      categoryLabel: 'Flat Icon',
      isStatic: true,
    });
    expect(resolveBotAvatarDisplay('backdrop:aurora')).toEqual({
      id: 'backdrop:aurora',
      label: 'Aurora',
      category: 'backdrop',
      categoryLabel: 'Backdrop',
      isStatic: true,
    });
    expect(resolveBotAvatarDisplay('3d:miku')).toEqual({
      id: '3d:miku',
      label: 'Miku',
      category: '3d',
      categoryLabel: '3D Character',
      isStatic: false,
    });
    expect(resolveBotAvatarDisplay('avatar:200')).toEqual({
      id: 'avatar:200',
      label: 'Lavender Antenna',
      category: 'robot',
      categoryLabel: 'Robot',
      isStatic: false,
    });
    expect(resolveBotAvatarDisplay('avatar:202')).toEqual({
      id: 'avatar:202',
      label: 'Coral Cat',
      category: 'robot',
      categoryLabel: 'Robot',
      isStatic: false,
    });
  });

  it('resolves current ids, retired static ids via fixed mod 11, bare numbers, legacy names, and fallbacks', () => {
    // Current ids (200..257)
    expect(resolveBotAvatar('avatar:200').slug).toBe('lavender-antenna');
    expect(resolveBotAvatar('avatar:200').id).toBe('avatar:200');
    expect(resolveBotAvatar('avatar:200').index).toBe(0);
    expect(resolveBotAvatar('avatar:210').slug).toBe('teal-astronaut');
    expect(resolveBotAvatar('avatar:210').id).toBe('avatar:210');
    expect(resolveBotAvatar('avatar:210').index).toBe(10);
    expect(resolveBotAvatar('avatar:211').slug).toBe('arctic-fox');
    expect(resolveBotAvatar('avatar:211').id).toBe('avatar:211');
    expect(resolveBotAvatar('avatar:211').index).toBe(11);
    expect(resolveBotAvatar('avatar:226').slug).toBe('ladybird');
    expect(resolveBotAvatar('avatar:226').id).toBe('avatar:226');
    expect(resolveBotAvatar('avatar:226').index).toBe(26);
    expect(resolveBotAvatar('avatar:227').slug).toBe('capybara');
    expect(resolveBotAvatar('avatar:227').id).toBe('avatar:227');
    expect(resolveBotAvatar('avatar:227').index).toBe(27);
    expect(resolveBotAvatar('avatar:235').slug).toBe('deer-fawn');
    expect(resolveBotAvatar('avatar:235').id).toBe('avatar:235');
    expect(resolveBotAvatar('avatar:235').index).toBe(35);
    expect(resolveBotAvatar('avatar:236').slug).toBe('white-wolf');
    expect(resolveBotAvatar('avatar:236').id).toBe('avatar:236');
    expect(resolveBotAvatar('avatar:236').index).toBe(36);
    expect(resolveBotAvatar('avatar:237').slug).toBe('alpaca');
    expect(resolveBotAvatar('avatar:237').id).toBe('avatar:237');
    expect(resolveBotAvatar('avatar:237').index).toBe(37);
    expect(resolveBotAvatar('avatar:238').slug).toBe('chameleon');
    expect(resolveBotAvatar('avatar:238').id).toBe('avatar:238');
    expect(resolveBotAvatar('avatar:238').index).toBe(38);
    expect(resolveBotAvatar('avatar:239').slug).toBe('copper-lantern');
    expect(resolveBotAvatar('avatar:239').id).toBe('avatar:239');
    expect(resolveBotAvatar('avatar:239').index).toBe(39);
    expect(resolveBotAvatar('avatar:240').slug).toBe('toucan');
    expect(resolveBotAvatar('avatar:240').id).toBe('avatar:240');
    expect(resolveBotAvatar('avatar:240').index).toBe(40);
    expect(resolveBotAvatar('avatar:241').slug).toBe('sea-turtle');
    expect(resolveBotAvatar('avatar:241').id).toBe('avatar:241');
    expect(resolveBotAvatar('avatar:241').index).toBe(41);
    expect(resolveBotAvatar('avatar:242').slug).toBe('moss-bot');
    expect(resolveBotAvatar('avatar:242').id).toBe('avatar:242');
    expect(resolveBotAvatar('avatar:242').index).toBe(42);
    expect(resolveBotAvatar('avatar:243').slug).toBe('fruit-bat');
    expect(resolveBotAvatar('avatar:243').id).toBe('avatar:243');
    expect(resolveBotAvatar('avatar:243').index).toBe(43);
    expect(resolveBotAvatar('avatar:244').slug).toBe('sakura-bot');
    expect(resolveBotAvatar('avatar:244').id).toBe('avatar:244');
    expect(resolveBotAvatar('avatar:244').index).toBe(44);
    expect(resolveBotAvatar('avatar:245').slug).toBe('cassette-bot');
    expect(resolveBotAvatar('avatar:245').id).toBe('avatar:245');
    expect(resolveBotAvatar('avatar:245').index).toBe(45);
    expect(resolveBotAvatar('avatar:246').slug).toBe('pufferfish');
    expect(resolveBotAvatar('avatar:246').id).toBe('avatar:246');
    expect(resolveBotAvatar('avatar:246').index).toBe(46);
    expect(resolveBotAvatar('avatar:247').slug).toBe('matcha-cup');
    expect(resolveBotAvatar('avatar:247').id).toBe('avatar:247');
    expect(resolveBotAvatar('avatar:247').index).toBe(47);
    expect(resolveBotAvatar('avatar:248').slug).toBe('sugar-glider');
    expect(resolveBotAvatar('avatar:248').id).toBe('avatar:248');
    expect(resolveBotAvatar('avatar:248').index).toBe(48);
    expect(resolveBotAvatar('avatar:249').slug).toBe('cloud-bot');
    expect(resolveBotAvatar('avatar:249').id).toBe('avatar:249');
    expect(resolveBotAvatar('avatar:249').index).toBe(49);
    expect(resolveBotAvatar('avatar:250').slug).toBe('boba-bot');
    expect(resolveBotAvatar('avatar:250').id).toBe('avatar:250');
    expect(resolveBotAvatar('avatar:250').index).toBe(50);
    expect(resolveBotAvatar('avatar:251').slug).toBe('clockwork-bot');
    expect(resolveBotAvatar('avatar:251').id).toBe('avatar:251');
    expect(resolveBotAvatar('avatar:251').index).toBe(51);
    expect(resolveBotAvatar('avatar:252').slug).toBe('prism-bot');
    expect(resolveBotAvatar('avatar:252').id).toBe('avatar:252');
    expect(resolveBotAvatar('avatar:252').index).toBe(52);
    expect(resolveBotAvatar('avatar:253').slug).toBe('samurai-bot');
    expect(resolveBotAvatar('avatar:253').id).toBe('avatar:253');
    expect(resolveBotAvatar('avatar:253').index).toBe(53);
    expect(resolveBotAvatar('avatar:254').slug).toBe('vinyl-bot');
    expect(resolveBotAvatar('avatar:254').id).toBe('avatar:254');
    expect(resolveBotAvatar('avatar:254').index).toBe(54);
    expect(resolveBotAvatar('avatar:255').slug).toBe('terrarium-bot');
    expect(resolveBotAvatar('avatar:255').id).toBe('avatar:255');
    expect(resolveBotAvatar('avatar:255').index).toBe(55);
    expect(resolveBotAvatar('avatar:256').slug).toBe('astro-cat-bot');
    expect(resolveBotAvatar('avatar:256').id).toBe('avatar:256');
    expect(resolveBotAvatar('avatar:256').index).toBe(56);
    expect(resolveBotAvatar('avatar:257').slug).toBe('arcade-bot');
    expect(resolveBotAvatar('avatar:257').id).toBe('avatar:257');
    expect(resolveBotAvatar('avatar:257').index).toBe(57);
    expect(resolveBotAvatar('200').slug).toBe('lavender-antenna');
    expect(resolveBotAvatar('210').slug).toBe('teal-astronaut');
    expect(resolveBotAvatar('211').slug).toBe('arctic-fox');
    expect(resolveBotAvatar('226').slug).toBe('ladybird');
    expect(resolveBotAvatar('227').slug).toBe('capybara');
    expect(resolveBotAvatar('235').slug).toBe('deer-fawn');
    expect(resolveBotAvatar('236').slug).toBe('white-wolf');
    expect(resolveBotAvatar('237').slug).toBe('alpaca');
    expect(resolveBotAvatar('238').slug).toBe('chameleon');
    expect(resolveBotAvatar('239').slug).toBe('copper-lantern');
    expect(resolveBotAvatar('240').slug).toBe('toucan');
    expect(resolveBotAvatar('241').slug).toBe('sea-turtle');
    expect(resolveBotAvatar('242').slug).toBe('moss-bot');
    expect(resolveBotAvatar('243').slug).toBe('fruit-bat');
    expect(resolveBotAvatar('244').slug).toBe('sakura-bot');
    expect(resolveBotAvatar('245').slug).toBe('cassette-bot');
    expect(resolveBotAvatar('246').slug).toBe('pufferfish');
    expect(resolveBotAvatar('247').slug).toBe('matcha-cup');
    expect(resolveBotAvatar('248').slug).toBe('sugar-glider');
    expect(resolveBotAvatar('249').slug).toBe('cloud-bot');
    expect(resolveBotAvatar('250').slug).toBe('boba-bot');
    expect(resolveBotAvatar('251').slug).toBe('clockwork-bot');
    expect(resolveBotAvatar('252').slug).toBe('prism-bot');
    expect(resolveBotAvatar('253').slug).toBe('samurai-bot');
    expect(resolveBotAvatar('254').slug).toBe('vinyl-bot');
    expect(resolveBotAvatar('255').slug).toBe('terrarium-bot');
    expect(resolveBotAvatar('256').slug).toBe('astro-cat-bot');
    expect(resolveBotAvatar('257').slug).toBe('arcade-bot');

    // Retired static ids (0..199) map deterministically via n % 11
    expect(resolveBotAvatar('avatar:0').index).toBe(0);
    expect(resolveBotAvatar('avatar:11').index).toBe(0);
    expect(resolveBotAvatar('avatar:139').index).toBe(139 % 11);
    expect(resolveBotAvatar('avatar:139').slug).toBe('midnight-owl');
    expect(resolveBotAvatar('avatar:153').index).toBe(153 % 11);
    expect(resolveBotAvatar('avatar:153').slug).toBe('teal-astronaut');
    expect(resolveBotAvatar('avatar:199').index).toBe(199 % 11);
    expect(resolveBotAvatar('avatar:199').slug).toBe('mint-cube');

    // Bare retired numbers
    expect(resolveBotAvatar('0').index).toBe(0);
    expect(resolveBotAvatar('11').index).toBe(0);
    expect(resolveBotAvatar('139').slug).toBe('midnight-owl');
    expect(resolveBotAvatar('153').slug).toBe('teal-astronaut');
    expect(resolveBotAvatar('199').slug).toBe('mint-cube');

    // Legacy names, empty, unknown, and out-of-range fall back to default (Lavender Antenna)
    for (const value of ['bot', 'rocket', 'broom', 'shield', 'spark', 'wrench', 'eye', 'brain', '', 'unknown', 'avatar:-1', 'avatar:258', '258', 'avatar:abc']) {
      const resolved = resolveBotAvatar(value);
      expect(resolved.index).toBe(0);
      expect(resolved.slug).toBe('lavender-antenna');
      expect(resolved.id).toBe('avatar:200');
    }
  });
});

describe('botVisuals activity state helpers', () => {
  it('counts only non-archived running managed sessions', () => {
    expect(countRunningManagedSessions([])).toBe(0);
    expect(
      countRunningManagedSessions([
        { status: 'running', archived_at: null },
        { status: 'idle', archived_at: null },
        { status: 'running', archived_at: '2026-12-22T12:00:00Z' },
        { status: 'faulted', archived_at: null },
        { status: 'running', archived_at: undefined },
      ]),
    ).toBe(2);
  });

  it('derives idle, waiting, and running activity states', () => {
    expect(botActivityState({ status: 'idle' }, 0)).toBe('idle');
    expect(botActivityState({ status: 'idle' }, 2)).toBe('waiting');
    expect(botActivityState({ status: 'running' }, 0)).toBe('running');
    expect(botActivityState({ status: 'running' }, 2)).toBe('running');
    expect(botActivityState({ status: 'faulted' }, 1)).toBe('waiting');
  });

  it('maps activity states to border classes', () => {
    expect(botActivityBorderClass('idle')).toBeNull();
    expect(botActivityBorderClass('waiting')).toBe('bot-border-waiting');
    expect(botActivityBorderClass('running')).toBe('bot-border-active');
  });

  it('reports waiting dot and labels when managed sessions are running', () => {
    const idleBot = { status: 'idle' as const, unread: false, attention: null };
    expect(botStatusDot(idleBot, 0)).toBeNull();
    expect(botStatusLabel(idleBot, 0)).toBe('idle');

    expect(botStatusDot(idleBot, 1)?.label).toBe('Waiting on 1 session');
    expect(botStatusLabel(idleBot, 1)).toBe('waiting on 1 session');

    expect(botStatusDot(idleBot, 3)?.label).toBe('Waiting on 3 sessions');
    expect(botStatusLabel(idleBot, 3)).toBe('waiting on 3 sessions');

    const runningBot = { status: 'running' as const, unread: false, attention: null };
    expect(botStatusDot(runningBot, 2)?.label).toBe('Working');
    expect(botStatusLabel(runningBot, 2)).toBe('working');

    const attentionBot = { status: 'idle' as const, unread: false, attention: 'permission' as const };
    expect(botStatusDot(attentionBot, 2)?.label).toBe('Needs permission');
    expect(botStatusLabel(attentionBot, 2)).toBe('needs permission');
  });
});

describe('botVisuals activity and compacting state', () => {
  it('prioritizes compacting > waiting > running > idle', () => {
    expect(botActivityState({ status: 'idle', attention: null }, 0, false)).toBe('idle');
    expect(botActivityState({ status: 'running', attention: null }, 0, false)).toBe('running');
    expect(botActivityState({ status: 'running', attention: 'permission' }, 0, false)).toBe('waiting');
    expect(botActivityState({ status: 'running', attention: 'permission' }, 0, true)).toBe('compacting');
    expect(botActivityState({ status: 'idle', attention: null }, 0, true)).toBe('compacting');
  });

  it('returns distinct compacting dot and label', () => {
    expect(botStatusLabel({ status: 'idle', unread: false, attention: null }, 0, true)).toBe('Compacting…');
    expect(botStatusLabel({ status: 'running', unread: false, attention: 'question' }, 0, true)).toBe('Compacting…');
    expect(botStatusDot({ status: 'running', unread: false, attention: null }, 0, true)).toEqual({
      className: 'bg-accent',
      label: 'Compacting…',
      compacting: true,
    });
  });

  it('derives unread/attention pulse notice only when not running or compacting', () => {
    expect(botAvatarNotice({ status: 'idle', unread: false, attention: null }, false)).toBeNull();
    expect(botAvatarNotice({ status: 'idle', unread: true, attention: null }, false)).toBe('unread');
    expect(botAvatarNotice({ status: 'idle', unread: false, attention: 'question' }, false)).toBe('attention');
    expect(botAvatarNotice({ status: 'idle', unread: true, attention: 'permission' }, false)).toBe('attention');
    expect(botAvatarNotice({ status: 'running', unread: true, attention: 'question' }, false)).toBeNull();
    expect(botAvatarNotice({ status: 'idle', unread: true, attention: 'question' }, true)).toBeNull();

    expect(botStatusDot({ status: 'idle', unread: true, attention: null }, 0, false)).toEqual({
      className: 'bg-success pulse-dot',
      label: 'Unread reply',
    });
    expect(botStatusDot({ status: 'idle', unread: false, attention: 'permission' }, 0, false)).toEqual({
      className: 'bg-warn pulse-dot',
      label: 'Needs permission',
    });
    expect(botStatusDot({ status: 'running', unread: false, attention: 'permission' }, 0, false)).toEqual({
      className: 'bg-warn',
      label: 'Needs permission',
    });
  });

  it('derives animated avatar mood with the full precedence table', () => {
    expect(botAvatarMood({ status: 'idle', unread: false, attention: null }, 0, false)).toBe('idle');
    expect(botAvatarMood({ status: 'idle', unread: true, attention: null }, 0, false)).toBe('happy');
    expect(botAvatarMood({ status: 'idle', unread: true, attention: null }, 2, false)).toBe('sleepy');
    expect(botAvatarMood({ status: 'running', unread: true, attention: null }, 2, false)).toBe('thinking');
    expect(botAvatarMood({ status: 'running', unread: true, attention: 'question' }, 2, false)).toBe('question');
    expect(botAvatarMood({ status: 'idle', unread: true, attention: 'permission' }, 0, false)).toBe('question');
    expect(botAvatarMood({ status: 'running', unread: true, attention: 'permission' }, 2, true)).toBe('sleepy');
    expect(botAvatarMood({ status: 'idle', unread: false, attention: 'question', compacting: true }, 0, false)).toBe('sleepy');
  });
});
