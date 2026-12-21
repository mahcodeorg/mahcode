import { describe, expect, it, vi } from 'vitest';
import { onProjectTerminalRequest, requestProjectTerminal } from './terminalRequest';

describe('terminalRequest', () => {
  it('only opens the terminal of the requested session', () => {
    const a = vi.fn();
    const b = vi.fn();
    const offA = onProjectTerminalRequest('a', a);
    const offB = onProjectTerminalRequest('b', b);
    requestProjectTerminal('b');
    expect(a).not.toHaveBeenCalled();
    expect(b).toHaveBeenCalledTimes(1);
    offB();
    requestProjectTerminal('b');
    expect(b).toHaveBeenCalledTimes(1);
    offA();
  });
});
