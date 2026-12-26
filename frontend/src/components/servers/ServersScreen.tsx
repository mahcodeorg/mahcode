import { ArrowLeft, CheckCircle2, ChevronRight, Link2, Pencil, Plus, Server, Smartphone, Trash2, XCircle } from 'lucide-react';
import { useMemo, useState } from 'react';
import { MISSING_PAIRING_MESSAGE, apiClientFor } from '../../api/transportFor';
import { RELAY_REVOKED_MESSAGE, TOKEN_REJECTED_MESSAGE, getAuthState, throttledMessage } from '../../store/authState';
import { isRelayServer, needsToken, type ServerConfig, type ServerDraft } from '../../store/servers';
import { useAuthClock } from '../../session/useAuthState';
import { ConnectionKindBadge } from '../layout/sidebar/ServerTabs';
import { Button, IconButton, Spinner } from '../ui/primitives';
import { RelayDevices } from './RelayDevices';
import { ServerForm } from './ServerForm';

const NOT_REMEMBERED = 'This token is not remembered on this device. Enter it again to connect.';
const REJECTED = 'The server rejected this token. Enter a valid token, then save to reconnect.';

type Check = { state: 'checking' } | { state: 'ok'; version: string } | { state: 'error'; message: string };

export function ServersScreen({
  servers,
  storageWarning,
  onAdd,
  onUpdate,
  onDelete,
  onConnect,
  onPair,
  onBack,
}: {
  servers: ServerConfig[];
  storageWarning?: string | null;
  onAdd: (draft: ServerDraft) => void;
  onUpdate: (id: string, draft: ServerDraft) => void;
  onDelete: (id: string) => void;
  onConnect: (server: ServerConfig, version: string) => void;
  /** Open the relay pairing screen (scan QR / paste link). */
  onPair: () => void;
  /** Back to the first-launch screen, when that is where we came from. */
  onBack?: () => void;
}) {
  const [editing, setEditing] = useState<ServerConfig | 'new' | null>(null);
  const [tokenPrompt, setTokenPrompt] = useState<string | null>(null);
  const [checks, setChecks] = useState<Record<string, Check>>({});
  const [devicesOf, setDevicesOf] = useState<ServerConfig | null>(null);
  const devicesApi = useMemo(() => (devicesOf ? apiClientFor(devicesOf) : null), [devicesOf]);

  const now = useAuthClock();

  const edit = (target: ServerConfig | 'new' | null, prompt: string | null = null) => {
    setTokenPrompt(prompt);
    setEditing(target);
  };

  const fail = (server: ServerConfig, message: string) =>
    setChecks((c) => ({ ...c, [server.id]: { state: 'error', message } }));

  const connect = async (server: ServerConfig) => {
    if (isRelayServer(server)) {
      // Relay entries have no token to re-enter: their credential is the pairing.
      if (needsToken(server)) return fail(server, MISSING_PAIRING_MESSAGE);
      if (getAuthState(server.id).kind === 'token_rejected') return fail(server, RELAY_REVOKED_MESSAGE);
    }
    if (needsToken(server)) {
      // The token was not remembered on this device: ask for it again.
      edit(server, NOT_REMEMBERED);
      return;
    }
    const auth = getAuthState(server.id);
    if (auth.kind === 'token_rejected') {
      // Retrying a rejected token only feeds the daemon's lockout counter.
      edit(server, REJECTED);
      return;
    }
    if (auth.kind === 'throttled') {
      setChecks((c) => ({ ...c, [server.id]: { state: 'error', message: throttledMessage(auth.until) } }));
      return;
    }
    setChecks((c) => ({ ...c, [server.id]: { state: 'checking' } }));
    try {
      const health = await apiClientFor(server).health();
      setChecks((c) => ({ ...c, [server.id]: { state: 'ok', version: health.version } }));
      onConnect(server, health.version);
    } catch (error) {
      setChecks((c) => ({ ...c, [server.id]: { state: 'error', message: (error as Error).message } }));
    }
  };

  return (
    <div className="app-shell scroll-thin overflow-y-auto">
      <div className="pt-safe pb-safe mx-auto max-w-xl px-4 py-8 sm:py-16">
        <div className="mb-8 flex items-center gap-3">
          <div className="flex h-10 w-10 items-center justify-center rounded-xl bg-accent text-accent-fg">
            <Server className="h-5 w-5" />
          </div>
          <div>
            <h1 className="text-xl font-semibold tracking-tight">mahcode</h1>
            <p className="text-sm text-muted">
              {servers.length === 0 ? 'Connect to mahcode on another computer.' : 'Choose a daemon to connect to.'}
            </p>
          </div>
        </div>

        {onBack && (
          <Button variant="ghost" className="mb-3 -ml-3" onClick={onBack}>
            <ArrowLeft className="h-4 w-4" /> Back
          </Button>
        )}

        {storageWarning && <p className="mb-4 text-sm text-danger">{storageWarning}</p>}

        {servers.length === 0 ? (
          <div className="rounded-2xl border border-dashed border-border bg-surface/50 p-8 text-center">
            <p className="mx-auto mb-5 max-w-sm text-sm text-muted">
              Nothing saved yet. Add the address of a computer running mahcode, or pair with it through the relay.
            </p>
            <div className="flex flex-wrap justify-center gap-2">
              <Button variant="primary" onClick={() => edit('new')}>
                <Plus className="h-4 w-4" /> Add server
              </Button>
              <Button variant="secondary" onClick={onPair}>
                <Link2 className="h-4 w-4" /> Pair via relay
              </Button>
            </div>
          </div>
        ) : (
          <ul className="space-y-2.5">
            {servers.map((server) => {
              const check = checks[server.id];
              const auth = getAuthState(server.id, now);
              const relayed = isRelayServer(server);
              return (
                <li key={server.id} className="overflow-hidden rounded-xl border border-border bg-surface transition-colors hover:border-border/80">
                  <div className="flex items-center gap-1 pr-2">
                    <button
                      type="button"
                      className="flex min-h-[64px] min-w-0 flex-1 flex-col justify-center rounded-l-xl px-4 py-2.5 text-left transition-colors hover:bg-raised/60"
                      onClick={() => void connect(server)}
                      disabled={check?.state === 'checking'}
                    >
                      <span className="flex items-center gap-2 font-medium text-fg">
                        <span className="truncate">{server.name}</span>
                        <ConnectionKindBadge relay={relayed} />
                        {check?.state === 'checking' && <Spinner className="text-muted" />}
                        {check?.state === 'ok' && <CheckCircle2 className="h-4 w-4 text-success" />}
                        {check?.state === 'error' && <XCircle className="h-4 w-4 text-danger" />}
                      </span>
                      <span className="mt-0.5 truncate font-mono text-xs text-muted">
                        {relayed ? (
                          `via relay · ${hostOf(server.relay!.relayUrl)}`
                        ) : (
                          <>
                            {server.baseUrl}
                            {server.token ? ' · token' : needsToken(server) ? ' · token required' : ''}
                          </>
                        )}
                      </span>
                      {auth.kind === 'token_rejected' && (
                        <span className="mt-0.5 text-xs text-danger">{relayed ? RELAY_REVOKED_MESSAGE : TOKEN_REJECTED_MESSAGE}</span>
                      )}
                      {auth.kind === 'throttled' && <span className="mt-0.5 text-xs text-warn">{throttledMessage(auth.until, now)}</span>}
                    </button>
                    {relayed ? (
                      <IconButton label={`Paired devices of ${server.name}`} onClick={() => setDevicesOf(server)}>
                        <Smartphone className="h-4 w-4" />
                      </IconButton>
                    ) : (
                      <IconButton label={`Edit ${server.name}`} onClick={() => edit(server)}>
                        <Pencil className="h-4 w-4" />
                      </IconButton>
                    )}
                    <IconButton
                      label={`Delete ${server.name}`}
                      onClick={() => {
                        if (window.confirm(`Remove server "${server.name}"?`)) onDelete(server.id);
                      }}
                    >
                      <Trash2 className="h-4 w-4" />
                    </IconButton>
                    <ChevronRight className="h-4 w-4 shrink-0 text-faint" aria-hidden />
                  </div>
                  {check?.state === 'error' && auth.kind === 'ok' && (
                    <p className="border-t border-border bg-danger/5 px-4 py-2 text-xs text-danger">{check.message}</p>
                  )}
                </li>
              );
            })}
            <li className="flex flex-wrap gap-2 pt-2">
              <Button variant="secondary" className="flex-1 justify-center" onClick={() => edit('new')}>
                <Plus className="h-4 w-4" /> Add server
              </Button>
              <Button variant="secondary" className="flex-1 justify-center" onClick={onPair}>
                <Link2 className="h-4 w-4" /> Pair via relay
              </Button>
            </li>
          </ul>
        )}
      </div>

      {devicesOf && devicesApi && (
        <RelayDevices api={devicesApi} serverName={devicesOf.name} onClose={() => setDevicesOf(null)} />
      )}

      {editing && (
        <ServerForm
          initial={editing === 'new' ? undefined : editing}
          notice={tokenPrompt ?? undefined}
          onClose={() => edit(null)}
          onSave={(draft) => {
            if (editing === 'new') onAdd(draft);
            else onUpdate(editing.id, draft);
            edit(null);
          }}
        />
      )}
    </div>
  );
}

function hostOf(url: string): string {
  try {
    return new URL(url).host;
  } catch {
    return url;
  }
}
