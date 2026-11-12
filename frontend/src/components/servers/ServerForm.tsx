import { useState } from 'react';
import { validateDraft, type ServerConfig, type ServerDraft } from '../../store/servers';
import { Button, Field, inputClass } from '../ui/primitives';
import { Sheet } from '../ui/Sheet';

export function ServerForm({
  initial,
  onSave,
  onClose,
}: {
  initial?: ServerConfig;
  onSave: (draft: ServerDraft) => void;
  onClose: () => void;
}) {
  const [name, setName] = useState(initial?.name ?? '');
  const [baseUrl, setBaseUrl] = useState(initial?.baseUrl ?? defaultBaseUrl());
  const [token, setToken] = useState(initial?.token ?? '');
  const [error, setError] = useState<string | null>(null);

  const submit = () => {
    const draft = { name, baseUrl, token };
    const problem = validateDraft(draft);
    if (problem) {
      setError(problem);
      return;
    }
    onSave(draft);
  };

  return (
    <Sheet
      title={initial ? 'Edit server' : 'Add server'}
      onClose={onClose}
      footer={
        <div className="flex justify-end gap-2">
          <Button variant="ghost" onClick={onClose}>
            Cancel
          </Button>
          <Button variant="primary" onClick={submit}>
            Save
          </Button>
        </div>
      }
    >
      <form
        className="space-y-4"
        onSubmit={(event) => {
          event.preventDefault();
          submit();
        }}
      >
        <Field label="Name">
          <input className={inputClass} value={name} onChange={(e) => setName(e.target.value)} placeholder="Workstation" autoFocus />
        </Field>
        <Field label="Base URL" hint="Address of the mahcode daemon, e.g. http://192.168.1.10:4040">
          <input
            className={inputClass}
            value={baseUrl}
            onChange={(e) => setBaseUrl(e.target.value)}
            placeholder="http://127.0.0.1:4040"
            inputMode="url"
            autoCapitalize="off"
            autoCorrect="off"
            spellCheck={false}
          />
        </Field>
        <Field label="Bearer token" hint="Optional. Required when the daemon sets MAHCODE_API_TOKEN.">
          <input
            className={inputClass}
            value={token}
            onChange={(e) => setToken(e.target.value)}
            type="password"
            autoComplete="off"
            placeholder="none"
          />
        </Field>
        {error && <p className="text-sm text-danger">{error}</p>}
        <button type="submit" className="hidden" />
      </form>
    </Sheet>
  );
}

/** When served over http(s) (dev server or daemon), default to the current origin. */
function defaultBaseUrl(): string {
  try {
    const { protocol, origin } = window.location;
    if (protocol === 'http:' || protocol === 'https:') {
      if (origin.includes('localhost') && !import.meta.env.DEV) return 'http://127.0.0.1:4040';
      return origin;
    }
  } catch {
    /* ignore */
  }
  return 'http://127.0.0.1:4040';
}
