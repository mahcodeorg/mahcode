import type { HostInfo, HostPlatform } from '../api/workspaces';

const PLATFORM_LABELS: Record<HostPlatform, string> = {
  linux: 'Linux',
  macos: 'macOS',
  windows: 'Windows',
};

export interface HostLabel {
  label: string;
  detail?: string;
}

/**
 * Formats a host display label (§3.1):
 * - Loopback requests show `"Local Linux"` / `"Local macOS"` / `"Local Windows"`.
 * - Remote requests show `configuredName || host.hostname`, with `host.hostname`
 *   as a muted `detail` when `configuredName` is set and differs.
 */
export function formatHostLabel(host: HostInfo, configuredName?: string): HostLabel {
  if (host.is_local_request) {
    return { label: `Local ${PLATFORM_LABELS[host.platform]}` };
  }

  const trimmed = configuredName?.trim();
  if (trimmed && trimmed !== host.hostname) {
    return { label: trimmed, detail: host.hostname };
  }

  return { label: trimmed || host.hostname };
}

/** Host section headers appear only when two or more hosts are connected (§5.2). */
export function shouldShowHostHeaders(hosts: readonly HostInfo[]): boolean {
  return hosts.length >= 2;
}

/** Filters hosts by id; an empty `hostFilter` returns all hosts. */
export function filterHosts(
  hosts: readonly HostInfo[],
  hostFilter: readonly string[],
): HostInfo[] {
  if (hostFilter.length === 0) {
    return [...hosts];
  }
  const allowed = new Set(hostFilter);
  return hosts.filter((host) => allowed.has(host.id));
}
