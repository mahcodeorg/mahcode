import { describe, expect, it } from 'vitest';
import type { HostInfo } from '../api/workspaces';
import { filterHosts, formatHostLabel, shouldShowHostHeaders } from './multiHost';

function makeHost(overrides: Partial<HostInfo> = {}): HostInfo {
  return {
    id: 'host-1',
    hostname: 'devbox.local',
    platform: 'linux',
    version: '1.0.0',
    is_local_request: false,
    ...overrides,
  };
}

describe('multiHost helpers (§3.1, §5.2)', () => {
  it('formats loopback labels for all three platforms', () => {
    expect(
      formatHostLabel(makeHost({ platform: 'linux', is_local_request: true }), 'Ignored'),
    ).toEqual({ label: 'Local Linux' });
    expect(
      formatHostLabel(makeHost({ platform: 'macos', is_local_request: true })),
    ).toEqual({ label: 'Local macOS' });
    expect(
      formatHostLabel(makeHost({ platform: 'windows', is_local_request: true })),
    ).toEqual({ label: 'Local Windows' });
  });

  it('formats remote labels with and without configuredName', () => {
    const remote = makeHost({ hostname: 'build-01.internal', is_local_request: false });
    expect(formatHostLabel(remote)).toEqual({ label: 'build-01.internal' });
    expect(formatHostLabel(remote, '   ')).toEqual({ label: 'build-01.internal' });
    expect(formatHostLabel(remote, 'build-01.internal')).toEqual({ label: 'build-01.internal' });
    expect(formatHostLabel(remote, 'Build Server')).toEqual({
      label: 'Build Server',
      detail: 'build-01.internal',
    });
  });

  it('shows host headers only when two or more hosts are connected', () => {
    expect(shouldShowHostHeaders([])).toBe(false);
    expect(shouldShowHostHeaders([makeHost({ id: 'a' })])).toBe(false);
    expect(shouldShowHostHeaders([makeHost({ id: 'a' }), makeHost({ id: 'b' })])).toBe(true);
  });

  it('filters hosts by id and returns all when filter is empty', () => {
    const hosts = [makeHost({ id: 'a' }), makeHost({ id: 'b' }), makeHost({ id: 'c' })];
    expect(filterHosts(hosts, [])).toEqual(hosts);
    expect(filterHosts(hosts, ['b', 'a']).map((h) => h.id)).toEqual(['a', 'b']);
    expect(filterHosts(hosts, ['missing'])).toEqual([]);
  });
});
