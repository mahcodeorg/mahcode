import { RefreshCw } from 'lucide-react';
import { useCallback, useEffect, useState } from 'react';
import type { ApiClient, McpReadMode } from '../../../api/http';
import type { McpServerStatus } from '../../../api/types';
import { Button, Spinner } from '../../ui/primitives';
import { Notice, SectionHeader } from '../SettingsParts';

export function McpSection({ api, sessionId }: { api?: ApiClient; sessionId?: string | null }) {
  const [servers, setServers] = useState<McpServerStatus[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);

  const load = useCallback(
    async (mode: McpReadMode) => {
      if (!api || !sessionId) return;
      setLoading(true);
      try {
        setServers(await api.listSessionMcp(sessionId, mode));
        setError(null);
      } catch (problem) {
        setError((problem as Error).message);
      } finally {
        setLoading(false);
      }
    },
    [api, sessionId],
  );

  useEffect(() => {
    void load('cached');
  }, [load]);

  return (
    <div className="space-y-6">
      <SectionHeader
        title="MCP servers"
        description="Servers configured for the open session's workspace (mcp.json / opencode.json). Read-only here; edit the config files to change them."
      />
      {!sessionId ? (
        <Notice>Open a session to see its MCP servers; they are resolved per workspace.</Notice>
      ) : (
        <div className="space-y-3">
          <div className="flex items-center gap-2">
            <Button variant="secondary" className="min-h-[32px] px-2.5 text-xs" disabled={loading} onClick={() => void load('refresh')}>
              {loading ? <Spinner className="h-3.5 w-3.5" /> : <RefreshCw className="h-3.5 w-3.5" aria-hidden />}
              <span>Refresh (connects to servers)</span>
            </Button>
          </div>
          {error && <Notice tone="danger">{error}</Notice>}
          {servers && servers.length === 0 && <Notice>No MCP servers configured for this workspace.</Notice>}
          {servers && servers.length > 0 && (
            <div className="overflow-hidden rounded-2xl bg-fg/[0.028] ring-1 ring-fg/[0.055] divide-y divide-fg/[0.055]">
              {servers.map((s) => (
                <div key={`${s.source}:${s.name}`} className="flex flex-wrap items-center justify-between gap-2 px-4 py-3 transition-colors hover:bg-fg/[0.02] sm:px-5">
                  <div className="min-w-0">
                    <div className="truncate text-sm font-medium text-fg">{s.name}</div>
                    <div className="truncate text-[11px] text-muted">{s.source}</div>
                  </div>
                  <span className="max-w-full truncate rounded-md bg-raised px-1.5 py-0.5 text-[11px] text-muted" title={s.status}>
                    {s.status}
                  </span>
                </div>
              ))}
            </div>
          )}
        </div>
      )}
    </div>
  );
}
