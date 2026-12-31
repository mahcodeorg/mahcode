import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { resetAuthStates } from '../store/authState';
import { OLD_SERVER_MESSAGE, type PushController } from './controller';
import { pushWorld } from './fake.testutil';

beforeEach(() => {
  vi.useFakeTimers();
  resetAuthStates();
});
afterEach(() => vi.useRealTimers());

/** Lets the queued passes and the token events run. */
const settle = () => vi.advanceTimersByTimeAsync(0);

async function start(world: ReturnType<typeof pushWorld>): Promise<PushController> {
  const push = world.make();
  push.setServers([world.a, world.b]);
  await settle();
  return push;
}

describe('PushController', () => {
  it('asks nothing and registers nowhere until the switch is on', async () => {
    const world = pushWorld();
    await start(world);
    expect(world.phone.asked).toBe(0);
    expect(world.phone.registered).toBe(0);
    expect(world.daemons.a!.posts).toBe(0);
  });

  it('registers only with the servers turned on, each with its own choices', async () => {
    const world = pushWorld();
    const push = await start(world);
    await push.enable('a');
    expect([...world.daemons.a!.rows.values()]).toEqual([
      {
        platform: 'apns',
        token: 'token-1',
        app_id: 'dev.mahcode.app',
        environment: 'sandbox',
        device_name: 'Test phone',
        include_title: false,
        kinds: ['turn_finished', 'needs_input', 'permission'],
      },
    ]);
    expect(world.daemons.b!.posts).toBe(0);
    await push.enable('b');
    await push.configure('b', { kinds: ['needs_input'], includeTitle: true });
    expect([...world.daemons.b!.rows.values()]).toMatchObject([{ kinds: ['needs_input'], include_title: true }]);
    expect(world.phone.asked).toBe(1);
  });

  it('stays off when the permission is denied', async () => {
    const world = pushWorld();
    world.phone.answer = 'denied';
    const push = await start(world);
    await push.enable('a');
    expect(push.snapshot('a')).toMatchObject({ permission: 'denied', prefs: { enabled: false } });
    expect(world.phone.registered).toBe(0);
    expect(world.daemons.a!.posts).toBe(0);
  });

  it('never calls register() in a build without push', async () => {
    const world = pushWorld();
    world.phone.configured = false;
    const push = await start(world);
    await push.enable('a');
    expect(push.snapshot('a').info?.configured).toBe(false);
    expect(world.phone.asked).toBe(0);
    expect(world.phone.registered).toBe(0);
  });

  it('registers once per app start', async () => {
    const world = pushWorld();
    const first = await start(world);
    await first.enable('a');
    await first.sync();
    expect(world.daemons.a!.posts).toBe(1);
    await start(world);
    expect(world.daemons.a!.posts).toBe(2);
    expect(world.daemons.a!.rows.size).toBe(1);
    expect(world.phone.asked).toBe(1);
  });

  it('moves every server to a new token and drops the old row', async () => {
    const world = pushWorld();
    const push = await start(world);
    await push.enable('a');
    await push.enable('b');
    world.phone.rotate('token-2');
    await settle();
    expect(world.daemons.a!.tokens()).toEqual(['token-2']);
    expect(world.daemons.b!.tokens()).toEqual(['token-2']);
  });

  it('tries an offline server again until it answers', async () => {
    const world = pushWorld();
    const push = await start(world);
    world.daemons.a!.online = false;
    await push.enable('a');
    await push.enable('b');
    expect(world.daemons.b!.rows.size).toBe(1);
    expect(push.snapshot('a')).toMatchObject({ prefs: { enabled: true }, error: expect.stringContaining('Cannot reach') });
    world.daemons.a!.online = true;
    await vi.advanceTimersByTimeAsync(31_000);
    expect(world.daemons.a!.rows.size).toBe(1);
    expect(push.snapshot('a').error).toBeNull();
  });

  it('says a daemon without the routes is too old', async () => {
    const world = pushWorld();
    world.daemons.a!.old = true;
    const push = await start(world);
    await push.enable('a');
    expect(push.snapshot('a').error).toBe(OLD_SERVER_MESSAGE);
  });

  it('deletes the device when turned off, later if the server is offline', async () => {
    const world = pushWorld();
    const push = await start(world);
    await push.enable('a');
    world.daemons.a!.online = false;
    await push.disable('a');
    expect(world.daemons.a!.rows.size).toBe(1);
    world.daemons.a!.online = true;
    await vi.advanceTimersByTimeAsync(31_000);
    expect(world.daemons.a!.rows.size).toBe(0);
    expect(push.snapshot('a').prefs.enabled).toBe(false);
    expect(push.snapshot('a').prefs.deviceId).toBeUndefined();
  });

  it('deletes the device of a removed server and keeps no copy of its secrets', async () => {
    const world = pushWorld();
    const push = await start(world);
    await push.enable('a');
    await push.forget(world.a);
    expect(world.daemons.a!.rows.size).toBe(0);
    expect(await world.vault.getRelaySecrets('push.a')).toBeNull();
  });

  it('finishes removing an offline server after a restart', async () => {
    const world = pushWorld();
    const push = await start(world);
    await push.enable('a');
    world.daemons.a!.online = false;
    await push.forget(world.a);
    push.dispose();
    expect(await world.vault.getRelaySecrets('push.a')).toEqual(world.a.relaySecrets);
    expect(world.store.getItem('mahcode.push.v1')).not.toContain('secret-a');

    world.daemons.a!.online = true;
    const next = world.make();
    next.setServers([world.b]);
    await settle();
    expect(world.daemons.a!.rows.size).toBe(0);
    expect(await world.vault.getRelaySecrets('push.a')).toBeNull();
  });
});
