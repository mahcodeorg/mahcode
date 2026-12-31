import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { ApiError } from '../api/errors';
import type { ApiClient } from '../api/http';
import { resetAuthStates } from '../store/authState';
import type { ServerConfig } from '../store/servers';
import { OLD_SERVER_MESSAGE, PushController, type PushDeps } from './controller';
import { pushWorld } from './fake.testutil';
import { loadPushState, savePushState } from './store';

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

  it('does nothing before the server list is there, so no deletion is lost', async () => {
    const world = pushWorld();
    const first = await start(world);
    await first.enable('a');
    world.daemons.a!.online = false;
    await first.disable('a');
    first.dispose();
    world.daemons.a!.online = true;

    const next = world.make();
    await next.refresh();
    await next.sync();
    expect(world.daemons.a!.rows.size).toBe(1);
    next.setServers([world.a]);
    await settle();
    expect(world.daemons.a!.rows.size).toBe(0);
  });

  it('calls no server before the list is there', async () => {
    const world = pushWorld();
    // No token to miss: only the missing list can hold this deletion back.
    const lan: ServerConfig = { id: 'a', name: 'lan', baseUrl: 'http://10.0.0.2' };
    world.store.setItem(
      'mahcode.push.v1',
      JSON.stringify({ servers: {}, removals: [{ server: lan, deviceId: 'd', forgotten: false, since: Date.now() }] }),
    );
    const client = vi.fn<PushDeps['client']>();
    const push = new PushController({ native: world.phone, store: world.store, vault: world.vault, client });
    await push.refresh();
    await push.sync();
    expect(client).not.toHaveBeenCalled();
  });

  it('does not take an answer to a call without the token as the deletion', async () => {
    const world = pushWorld();
    const calls: string[] = [];
    const lan: ServerConfig = { id: 'a', name: 'lan', baseUrl: 'http://10.0.0.2', hasToken: true, token: 't' };
    const client: PushDeps['client'] = (server) => ({
      api: {
        workspaceClient: () => ({
          request: (method: string, path: string, body?: unknown) => {
            calls.push(method);
            if (!server.token) return Promise.reject(new ApiError('401', 401));
            return world.daemons.a!.request(method, path, body);
          },
        }),
      } as unknown as ApiClient,
      release: () => undefined,
    });
    const push = new PushController({ native: world.phone, store: world.store, vault: world.vault, client });
    push.setServers([lan]);
    await settle();
    await push.enable('a');
    expect(world.daemons.a!.rows.size).toBe(1);

    push.setServers([{ ...lan, token: undefined }]);
    await settle();
    calls.length = 0;
    await push.disable('a');
    expect(calls).toEqual([]);
    expect(world.daemons.a!.rows.size).toBe(1);

    push.setServers([lan]);
    await settle();
    expect(world.daemons.a!.rows.size).toBe(0);
  });

  it('keeps the machine id a server tells, and copes with one that tells none', async () => {
    const world = pushWorld();
    world.daemons.a!.machineId = 'abc';
    const push = await start(world);
    await push.enable('a');
    await push.enable('b');
    expect(push.machineIds()).toEqual({ a: 'abc', b: undefined });
  });

  it('finds and deletes the row of a registration whose answer was lost', async () => {
    const world = pushWorld();
    const push = await start(world);
    world.daemons.a!.loseAnswer = true;
    await push.enable('a');
    expect(world.daemons.a!.rows.size).toBe(1);
    expect(push.snapshot('a').prefs.deviceId).toBeUndefined();
    const posts = world.daemons.a!.posts;
    await push.disable('a');
    expect(world.daemons.a!.rows.size).toBe(0);
    expect(world.daemons.a!.posts).toBe(posts);
  });

  it('registers again to learn the id when the row cannot be told apart', async () => {
    const world = pushWorld();
    const push = await start(world);
    world.daemons.a!.rows.set('other', {
      platform: 'apns',
      token: 'another-device',
      app_id: 'dev.mahcode.app',
      environment: 'sandbox',
      include_title: false,
      kinds: [],
    });
    world.daemons.a!.loseAnswer = true;
    await push.enable('a');
    // A second row ending like this phone's: neither can be taken for it.
    world.daemons.a!.rows.set('twin', { ...world.daemons.a!.rows.get('other')!, token: 'x-token-1' });
    world.daemons.a!.loseAnswer = false;
    const posts = world.daemons.a!.posts;
    await push.disable('a');
    expect(world.daemons.a!.tokens()).toEqual(['another-device', 'x-token-1']);
    expect(world.daemons.a!.posts).toBe(posts + 1);
  });

  it('drops the token once off everywhere, and asks for a new one when turned on again', async () => {
    const world = pushWorld();
    const push = await start(world);
    await push.enable('a');
    await push.enable('b');
    await push.disable('a');
    expect(world.phone.unregistered).toBe(0);
    await push.disable('b');
    expect(world.phone.unregistered).toBe(1);
    await push.sync();
    expect(world.phone.unregistered).toBe(1);
    const asked = world.phone.registered;
    await push.enable('a');
    expect(world.phone.registered).toBe(asked + 1);
    await push.forget(world.a);
    expect(world.phone.unregistered).toBe(2);
  });

  it('never drops a token it did not ask for', async () => {
    const world = pushWorld();
    const push = await start(world);
    await push.disable('a');
    expect(world.phone.unregistered).toBe(0);
  });

  it.each(['switched off', 'removed'])('deletes both rows when a new token’s answer was lost and the server is %s', async (how) => {
    const world = pushWorld();
    const push = await start(world);
    await push.enable('a');
    world.daemons.a!.loseAnswer = true;
    world.phone.rotate('token-2');
    await settle();
    expect(world.daemons.a!.tokens()).toEqual(['token-1', 'token-2']);
    await (how === 'removed' ? push.forget(world.a) : push.disable('a'));
    expect(world.daemons.a!.tokens()).toEqual([]);
    expect(loadPushState(world.store).removals).toEqual([]);
  });

  it('registers nothing anew when the lost answer was about the row it already knows', async () => {
    const world = pushWorld();
    const push = await start(world);
    await push.enable('a');
    world.daemons.a!.loseAnswer = true;
    await push.configure('a', { includeTitle: true });
    const posts = world.daemons.a!.posts;
    await push.disable('a');
    expect(world.daemons.a!.tokens()).toEqual([]);
    expect(world.daemons.a!.posts).toBe(posts);
    expect(loadPushState(world.store).removals).toEqual([]);
  });

  it('clears only the finished one of two searches on a server', async () => {
    const world = pushWorld();
    // No token arrives, so the search that would have to register has to wait.
    world.phone.register = async () => undefined;
    const row = { platform: 'apns' as const, app_id: 'dev.mahcode.app', environment: 'sandbox' as const, include_title: false, kinds: [] };
    world.daemons.a!.rows.set('one', { ...row, token: 'first-aaaaaa' });
    world.daemons.a!.rows.set('two', { ...row, token: 'second-bbbbbb' });
    world.daemons.a!.rows.set('three', { ...row, token: 'third-bbbbbb' });
    const search = (tokenSuffix: string) => ({
      server: { ...world.a, relaySecrets: undefined },
      match: { appId: 'dev.mahcode.app', tokenSuffix },
      forgotten: false,
      since: Date.now(),
    });
    savePushState(world.store, { servers: {}, removals: [search('aaaaaa'), search('bbbbbb')] });
    const push = world.make();
    push.setServers([world.a]);
    await settle();
    push.dispose();
    expect([...world.daemons.a!.rows.keys()]).toEqual(['two', 'three']);
    expect(loadPushState(world.store).removals.map((r) => r.match?.tokenSuffix)).toEqual(['bbbbbb']);
  });
});

describe('one daemon added twice', () => {
  /** `a` and `b` are two ways to the same daemon; each has its own choices. */
  async function twice() {
    const world = pushWorld();
    const daemon = world.daemons.a!;
    world.daemons.b = daemon;
    const push = await start(world);
    await push.enable('a');
    await push.enable('b');
    await push.configure('a', { kinds: ['needs_input'] });
    await push.configure('b', { kinds: ['permission'], includeTitle: true });
    expect(daemon.rows.size).toBe(1);
    const row = () => [...daemon.rows.values()][0];
    return { world, daemon, push, row };
  }

  it('posts once per change, not at every pass', async () => {
    const { daemon, push } = await twice();
    const posts = daemon.posts;
    await push.sync();
    await push.sync();
    expect(daemon.posts).toBe(posts);
    await push.configure('a', { includeTitle: true });
    await settle();
    // The shared row changed: each entry sends it once.
    expect(daemon.posts).toBe(posts + 2);
    await push.sync();
    expect(daemon.posts).toBe(posts + 2);
  });

  it.each([
    ['on first', 'a', 'b'],
    ['off first', 'b', 'a'],
  ])('never sends the title against a switch that is off (%s)', async (_name, first, second) => {
    const world = pushWorld();
    const daemon = world.daemons.a!;
    world.daemons.b = daemon;
    const push = await start(world);
    // `a` wants the title, `b` does not.
    await push.configure('a', { includeTitle: true });
    await push.enable(first);
    const alone = daemon.received.length;
    await push.enable(second);
    await settle();
    expect(daemon.received.slice(alone).map((r) => r.include_title)).not.toContain(true);
    expect([...daemon.rows.values()]).toMatchObject([{ include_title: false }]);
    const posts = daemon.posts;
    await push.sync();
    await push.sync();
    expect(daemon.posts).toBe(posts);
  });

  it('corrects the row when two entries register before either knows they share it', async () => {
    const world = pushWorld();
    const daemon = world.daemons.a!;
    world.daemons.b = daemon;
    const push = await start(world);
    daemon.online = false;
    await push.configure('b', { includeTitle: true, kinds: ['permission'] });
    await push.configure('a', { kinds: ['needs_input'] });
    await push.enable('a');
    await push.enable('b');
    daemon.online = true;
    await vi.advanceTimersByTimeAsync(31_000);
    expect([...daemon.rows.values()]).toMatchObject([{ include_title: false, kinds: ['needs_input', 'permission'] }]);
    const posts = daemon.posts;
    await vi.advanceTimersByTimeAsync(3_600_000);
    expect(daemon.posts).toBe(posts);
  });

  it('sends the same merged choices after a restart', async () => {
    const { world, daemon, push } = await twice();
    push.dispose();
    const before = daemon.received.length;
    const next = world.make();
    next.setServers([world.b, world.a]);
    await settle();
    const after = daemon.received.slice(before);
    expect(after).toHaveLength(2);
    for (const sent of after) expect(sent).toMatchObject({ include_title: false, kinds: ['needs_input', 'permission'] });
  });

  it('asks for every kind either entry wants, and the title once the one without it is off', async () => {
    const { push, row } = await twice();
    expect(row()).toMatchObject({ include_title: false, kinds: ['needs_input', 'permission'] });
    await push.disable('a');
    await settle();
    expect(row()).toMatchObject({ include_title: true, kinds: ['permission'] });
  });

  it('keeps the row for the other entry when one is switched off', async () => {
    const { daemon, push, row } = await twice();
    await push.disable('b');
    // The same row, never deleted.
    expect([...daemon.rows.keys()]).toEqual(['device-1']);
    expect(row()).toMatchObject({ kinds: ['needs_input'], include_title: false });
    expect(push.snapshot('a').prefs.enabled).toBe(true);
  });

  it('keeps the row for the other entry when one is removed', async () => {
    const { world, daemon, push, row } = await twice();
    await push.forget(world.b);
    expect([...daemon.rows.keys()]).toEqual(['device-1']);
    expect(row()).toMatchObject({ kinds: ['needs_input'], include_title: false });
    expect(loadPushState(world.store).removals).toEqual([]);
    expect(await world.vault.getRelaySecrets('push.b')).toBeNull();
  });

  it('deletes the row with the last entry switched off', async () => {
    const { world, daemon, push } = await twice();
    await push.disable('a');
    expect(daemon.rows.size).toBe(1);
    await push.disable('b');
    expect(daemon.rows.size).toBe(0);
    expect(loadPushState(world.store).removals).toEqual([]);
  });

  it('leaves the shared row alone when it is what a lost answer’s search finds', async () => {
    const world = pushWorld();
    const daemon = world.daemons.a!;
    world.daemons.b = daemon;
    const push = await start(world);
    await push.enable('a');
    daemon.loseAnswer = true;
    await push.enable('b');
    daemon.loseAnswer = false;
    // `b` never learned an id: only the search can tell what it leaves behind.
    expect(push.snapshot('b').prefs.deviceId).toBeUndefined();
    await push.disable('b');
    expect([...daemon.rows.keys()]).toEqual(['device-1']);
    expect(loadPushState(world.store).removals).toEqual([]);
  });
});
