import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import type { DeviceKind, Probe } from '../../lib/localDaemon';
import { FirstRunScreen, INSTALL_COMMAND, START_COMMAND } from './FirstRunScreen';

const noop = () => undefined;
const render = (device: DeviceKind, probe: Exclude<Probe, { kind: 'ok' }> = { kind: 'absent' }) =>
  renderToStaticMarkup(
    <FirstRunScreen probe={probe} device={device} onOtherComputer={noop} onPair={noop} onAddWithToken={noop} />,
  );
const baseUrl = 'http://127.0.0.1:4040';

describe('FirstRunScreen', () => {
  it('shows how to install and start on a computer', () => {
    const html = render('computer');
    expect(html).toContain('isn’t running on this computer yet');
    expect(html).toContain(INSTALL_COMMAND);
    expect(html).toContain(START_COMMAND);
    expect(html).toContain('Connect to another computer');
  });

  it('leads with pairing on a phone and offers no install command', () => {
    const html = render('phone');
    expect(html).toContain('Pair with your computer');
    expect(html).not.toContain('install.sh');
  });

  it('does not offer the install command on Windows', () => {
    const html = render('windows');
    expect(html).toContain('Windows isn’t supported yet');
    expect(html).not.toContain('install.sh');
  });

  it('says what is wrong when something answers but cannot be used', () => {
    expect(render('computer', { kind: 'refused', baseUrl })).toContain('turns this app away');
    expect(render('computer', { kind: 'token', baseUrl })).toContain('Enter the token');
  });

  it('never says daemon', () => {
    for (const device of ['computer', 'phone', 'windows'] as const) {
      expect(render(device)).not.toMatch(/daemon/i);
    }
  });
});
