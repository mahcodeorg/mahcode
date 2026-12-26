import { useState } from 'react';
import { normalizeBaseUrl, validateDraft, type ServerConfig, type ServerDraft } from '../../store/servers';
import { defaultRememberToken } from '../../store/platformVault';
import { LOOPBACK_URL } from '../../lib/localDaemon';
import { currentPlatform, isCapacitorNative } from '../../lib/platform';
import { TOKEN_TRANSPORT_MESSAGE, canSendToken } from '../../store/tokenPolicy';
import { Button, Field, inputClass } from '../ui/primitives';
import { Sheet } from '../ui/Sheet';

const REMEMBERED_WHERE = {
  android: 'Stored in encrypted storage on this device.',
  ios: 'Stored in the iOS Keychain on this iPhone.',
  macos: 'Stored in the macOS Keychain on this Mac.',
  web: 'Stored in browser storage.',
} as const;

export function ServerForm({
  initial,
  notice,
  onSave,
  onClose,
}: {
  initial?: ServerConfig;
  /** Shown above the fields, e.g. when a token must be re-entered. */
  notice?: string;
  onSave: (draft: ServerDraft) => void;
  onClose: () => void;
}) {
  const [name, setName] = useState(initial?.name ?? '');
  const [baseUrl, setBaseUrl] = useState(initial?.baseUrl ?? defaultBaseUrl());
  const [token, setToken] = useState(initial?.token ?? '');
  const [rememberToken, setRememberToken] = useState(initial?.rememberToken ?? defaultRememberToken());
  const [error, setError] = useState<string | null>(null);
  const insecure = token.trim() !== '' && baseUrl.trim() !== '' && !canSendToken(normalizeBaseUrl(baseUrl));

  const submit = () => {
    const draft = { name, baseUrl, token, rememberToken };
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
        {notice && <p className="rounded-lg border border-border bg-raised px-3 py-2 text-sm text-fg">{notice}</p>}
        <Field label="Name">
          <input
            className={inputClass}
            value={name}
            onChange={(e) => setName(e.target.value)}
            placeholder="Workstation"
            autoFocus={!notice}
          />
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
            autoFocus={Boolean(notice)}
          />
        </Field>
        {insecure && <p className="text-sm text-danger">{TOKEN_TRANSPORT_MESSAGE} Use an https:// URL.</p>}
        <label className="flex min-h-[44px] items-center gap-3 text-sm text-fg">
          <input
            type="checkbox"
            className="h-4 w-4 accent-accent"
            checked={rememberToken}
            onChange={(e) => setRememberToken(e.target.checked)}
          />
          <span>
            Remember token on this device
            <span className="block text-xs text-muted">
              {rememberToken ? REMEMBERED_WHERE[currentPlatform()] : 'Kept until the app or tab is closed.'}
            </span>
          </span>
        </label>
        {error && <p className="text-sm text-danger">{error}</p>}
        <button type="submit" className="hidden" />
      </form>
    </Sheet>
  );
}

/** The page's own origin when served over http(s), else this computer. */
export function defaultBaseUrl(): string {
  try {
    const { protocol, origin } = window.location;
    // The phone apps serve the page from their own shell.
    if (!isCapacitorNative() && (protocol === 'http:' || protocol === 'https:')) return origin;
  } catch {
    /* ignore */
  }
  return LOOPBACK_URL;
}
