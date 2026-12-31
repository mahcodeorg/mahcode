import { describe, expect, it, vi } from 'vitest';
import { detectMacPush, MAC_PUSH_TAP_EVENT, MAC_PUSH_TOKEN_EVENT } from './macNative';
import { fakeMacShell } from './fakeMac.testutil';

describe('push over the Mac bridge', () => {
  it('is absent in an app shell that does not know push', async () => {
    const shell = fakeMacShell({ old: true });
    expect(await detectMacPush(shell.bridge, shell.target)).toBeNull();
    expect(shell.ops()).toEqual(['push.info']);
  });

  it('hands over a tap that started the app, also to a late listener', async () => {
    const tap = { session_id: 's', kind: 'needs_input', machine_id: 'm' };
    const shell = fakeMacShell({ early: { taps: [tap], token: 'aa', error: 'x' } });
    const push = (await detectMacPush(shell.bridge, shell.target))!;
    await Promise.resolve();
    const tapped = vi.fn();
    const token = vi.fn();
    const error = vi.fn();
    push.onTap(tapped);
    push.onToken(token);
    push.onTokenError(error);
    expect(tapped).toHaveBeenCalledExactlyOnceWith(tap);
    expect(token).toHaveBeenCalledExactlyOnceWith('aa');
    expect(error).toHaveBeenCalledExactlyOnceWith('x');
  });

  it('passes on later events', async () => {
    const shell = fakeMacShell();
    const push = (await detectMacPush(shell.bridge, shell.target))!;
    const token = vi.fn();
    const tapped = vi.fn();
    push.onToken(token);
    push.onTap(tapped);
    shell.emit(MAC_PUSH_TOKEN_EVENT, 'bb');
    shell.emit(MAC_PUSH_TOKEN_EVENT, 7);
    shell.emit(MAC_PUSH_TAP_EVENT, { session_id: 's' });
    expect(token.mock.calls).toEqual([['bb']]);
    expect(tapped).toHaveBeenCalledWith({ session_id: 's' });
  });

  it('asks the app for everything else', async () => {
    const shell = fakeMacShell();
    const push = (await detectMacPush(shell.bridge, shell.target))!;
    expect(push.platform).toBe('apns');
    expect(await push.info()).toMatchObject({ configured: true, deviceName: 'Test Mac' });
    expect(await push.permission()).toBe('prompt');
    expect(await push.requestPermission()).toBe('granted');
    await push.register();
    await push.unregister();
    await push.setOpenSession('abc');
    expect(shell.sent.slice(-3)).toEqual([
      { op: 'push.register' },
      { op: 'push.unregister' },
      { op: 'push.setOpenSession', sessionId: 'abc' },
    ]);
  });
});
