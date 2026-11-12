import { CheckCircle2, Pencil, Plus, Server, Trash2, XCircle } from 'lucide-react';
import { useState } from 'react';
import { ApiClient } from '../../api/http';
import type { ServerConfig, ServerDraft } from '../../store/servers';
import { Button, IconButton, Spinner } from '../ui/primitives';
import { ServerForm } from './ServerForm';

type Check = { state: 'checking' } | { state: 'ok'; version: string } | { state: 'error'; message: string };

export function ServersScreen({
  servers,
  onAdd,
  onUpdate,
  onDelete,
  onConnect,
}: {
  servers: ServerConfig[];
  onAdd: (draft: ServerDraft) => void;
  onUpdate: (id: string, draft: ServerDraft) => void;
  onDelete: (id: string) => void;
  onConnect: (server: ServerConfig, version: string) => void;
}) {
  const [editing, setEditing] = useState<ServerConfig | 'new' | null>(null);
  const [checks, setChecks] = useState<Record<string, Check>>({});

  const connect = async (server: ServerConfig) => {
    setChecks((c) => ({ ...c, [server.id]: { state: 'checking' } }));
    try {
      const health = await new ApiClient(server).health();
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
            <p className="text-sm text-muted">Choose a daemon to connect to.</p>
          </div>
        </div>

        {servers.length === 0 ? (
          <div className="rounded-2xl border border-dashed border-border p-8 text-center">
            <p className="mb-4 text-sm text-muted">No servers yet. Add the address of a running mahcode daemon.</p>
            <Button variant="primary" onClick={() => setEditing('new')}>
              <Plus className="h-4 w-4" /> Add server
            </Button>
          </div>
        ) : (
          <ul className="space-y-2">
            {servers.map((server) => {
              const check = checks[server.id];
              return (
                <li key={server.id} className="rounded-xl border border-border bg-surface">
                  <div className="flex items-center gap-1 pr-1">
                    <button
                      type="button"
                      className="flex min-h-[60px] min-w-0 flex-1 flex-col justify-center rounded-l-xl px-4 py-2 text-left hover:bg-raised/60"
                      onClick={() => void connect(server)}
                      disabled={check?.state === 'checking'}
                    >
                      <span className="flex items-center gap-2 font-medium">
                        {server.name}
                        {check?.state === 'checking' && <Spinner className="text-muted" />}
                        {check?.state === 'ok' && <CheckCircle2 className="h-4 w-4 text-success" />}
                        {check?.state === 'error' && <XCircle className="h-4 w-4 text-danger" />}
                      </span>
                      <span className="truncate font-mono text-xs text-muted">
                        {server.baseUrl}
                        {server.token ? ' · token' : ''}
                      </span>
                    </button>
                    <IconButton label={`Edit ${server.name}`} onClick={() => setEditing(server)}>
                      <Pencil className="h-4 w-4" />
                    </IconButton>
                    <IconButton
                      label={`Delete ${server.name}`}
                      onClick={() => {
                        if (window.confirm(`Remove server "${server.name}"?`)) onDelete(server.id);
                      }}
                    >
                      <Trash2 className="h-4 w-4" />
                    </IconButton>
                  </div>
                  {check?.state === 'error' && (
                    <p className="border-t border-border px-4 py-2 text-xs text-danger">{check.message}</p>
                  )}
                </li>
              );
            })}
            <li>
              <Button variant="ghost" className="w-full justify-start" onClick={() => setEditing('new')}>
                <Plus className="h-4 w-4" /> Add server
              </Button>
            </li>
          </ul>
        )}
      </div>

      {editing && (
        <ServerForm
          initial={editing === 'new' ? undefined : editing}
          onClose={() => setEditing(null)}
          onSave={(draft) => {
            if (editing === 'new') onAdd(draft);
            else onUpdate(editing.id, draft);
            setEditing(null);
          }}
        />
      )}
    </div>
  );
}
