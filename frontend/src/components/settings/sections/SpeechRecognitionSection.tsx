import { useCallback, useEffect, useRef, useState } from 'react';
import { ApiError } from '../../../api/errors';
import type { ApiClient } from '../../../api/http';
import { speechRecognitionApi, type SpeechSettings, type SpeechStatus, type SpeechTest } from '../../../api/speechRecognition';
import { Button, Spinner, inputClass } from '../../ui/primitives';
import { Notice, SectionHeader, SettingRow, SettingsGroup } from '../SettingsParts';

export type SpeechAction =
  | { type: 'save'; settings: SpeechSettings }
  | { type: 'download' }
  | { type: 'remove' }
  | { type: 'test' };

const megabytes = (bytes: number) => `${Math.round(bytes / 1_000_000)} MB`;

const STATES: Record<SpeechStatus['state'], string> = {
  off: 'Off. Download the model or choose a file to switch it on.',
  downloading: 'Downloading the model…',
  ready: 'Ready. Audio is turned into text on this computer and then deleted.',
  missing: 'The model file is missing.',
  failed: 'The download failed.',
  unsupported: 'This build or processor cannot run the built-in model. A local server still works.',
};

function settingsOf({ engine, file, server_url, server_model }: SpeechStatus): SpeechSettings {
  return { engine, file, server_url, server_model };
}

export function SpeechView({
  status,
  busy,
  failure,
  test,
  onAction,
}: {
  status: SpeechStatus;
  busy: boolean;
  failure: string | null;
  test: SpeechTest | null;
  onAction: (action: SpeechAction) => void;
}) {
  // What is being typed, until it is saved.
  const [engine, setEngine] = useState<SpeechSettings['engine'] | null>(null);
  const [path, setPath] = useState('');
  const [url, setUrl] = useState<string | null>(null);
  const [model, setModel] = useState<string | null>(null);
  const manage = status.can_manage;
  const chosen = engine ?? status.engine;
  const save = (change: Partial<SpeechSettings>) =>
    onAction({ type: 'save', settings: { ...settingsOf(status), ...change } });
  const percent = status.size_bytes ? Math.floor((100 * status.downloaded_bytes) / status.size_bytes) : 0;
  // The state describes the saved choice, not one still being filled in.
  const state =
    chosen !== status.engine
      ? 'Not saved yet.'
      : status.state === 'off' && chosen === 'server'
        ? 'Off. Enter the address and model name of your server.'
        : STATES[status.state];

  return (
    <div className="space-y-2.5">
      {failure && <Notice tone="danger">{failure}</Notice>}
      {status.error && <Notice tone="danger">{status.error}</Notice>}
      <SettingsGroup title="Model">
        <SettingRow title="Speech model" hint={state}>
          <select
            aria-label="Speech model"
            className={`${inputClass} sm:w-44`}
            value={chosen}
            disabled={busy || !manage}
            onChange={(event) => {
              const next = event.target.value as SpeechSettings['engine'];
              setEngine(next);
              if (next === 'parakeet') save({ engine: next });
            }}
          >
            <option value="parakeet">Parakeet v3</option>
            <option value="server">Local server</option>
          </select>
        </SettingRow>

        {chosen === 'parakeet' && status.state === 'downloading' && (
          <SettingRow title="Downloading" hint={`${megabytes(status.downloaded_bytes)} of ${megabytes(status.size_bytes)}`}>
            <progress aria-label="Download progress" className="h-2 w-32" max={100} value={percent} />
            <Button disabled={busy} onClick={() => onAction({ type: 'remove' })}>
              Cancel
            </Button>
          </SettingRow>
        )}

        {chosen === 'parakeet' && status.disk_bytes > 0 && (
          <SettingRow title="Downloaded model" hint={`${megabytes(status.disk_bytes)} on disk`}>
            {status.file && manage && (
              <Button disabled={busy} onClick={() => save({ file: null })}>
                Use it
              </Button>
            )}
            <Button variant="danger" disabled={busy} onClick={() => onAction({ type: 'remove' })}>
              Delete
            </Button>
          </SettingRow>
        )}

        {chosen === 'parakeet' && status.file && (
          <SettingRow title="File on this computer" hint={<span className="break-all">{status.file}</span>}>
            {manage && (
              <Button disabled={busy} onClick={() => save({ file: null })}>
                Stop using it
              </Button>
            )}
          </SettingRow>
        )}

        {chosen === 'parakeet' &&
          manage &&
          status.found.map((file) => (
            <SettingRow
              key={file.path}
              title={`Model found (${megabytes(file.size_bytes)})`}
              hint={<span className="break-all">{file.path}. Using it downloads nothing; the file is only read.</span>}
            >
              <Button disabled={busy} onClick={() => save({ file: file.path })}>
                Use this file
              </Button>
            </SettingRow>
          ))}

        {chosen === 'parakeet' && status.can_download && status.state !== 'downloading' && (
          <SettingRow title="Download the model" hint={`${megabytes(status.size_bytes)}, from Hugging Face, checked after download.`}>
            <Button variant="primary" disabled={busy} onClick={() => onAction({ type: 'download' })}>
              Download
            </Button>
          </SettingRow>
        )}

        {chosen === 'parakeet' && manage && status.state !== 'unsupported' && (
          <form
            className="flex flex-col gap-2.5 px-4 py-3.5 sm:flex-row sm:px-5"
            onSubmit={(event) => {
              event.preventDefault();
              if (path.trim()) save({ file: path.trim() });
            }}
          >
            <input
              aria-label="Path of a model file"
              placeholder="Full path to a model file"
              className={inputClass}
              spellCheck={false}
              value={path}
              onChange={(event) => setPath(event.target.value)}
            />
            <Button type="submit" className="shrink-0" disabled={busy || !path.trim()}>
              Use file
            </Button>
          </form>
        )}

        {chosen === 'server' && (
          <form
            className="flex flex-col gap-2.5 px-4 py-3.5 sm:px-5"
            onSubmit={(event) => {
              event.preventDefault();
              save({ engine: 'server', server_url: url ?? status.server_url, server_model: model ?? status.server_model });
            }}
          >
            <p className="text-[12.5px] leading-snug text-muted">
              An OpenAI-compatible transcription server on this computer. mahcode refuses other addresses; what your
              server does with the audio is up to it.
            </p>
            <input
              aria-label="Server address"
              placeholder="http://127.0.0.1:8000"
              className={inputClass}
              spellCheck={false}
              disabled={!manage}
              value={url ?? status.server_url}
              onChange={(event) => setUrl(event.target.value)}
            />
            <input
              aria-label="Model name"
              placeholder="Model name"
              className={inputClass}
              spellCheck={false}
              disabled={!manage}
              value={model ?? status.server_model}
              onChange={(event) => setModel(event.target.value)}
            />
            {manage && (
              <Button type="submit" variant="primary" className="self-start" disabled={busy}>
                Save
              </Button>
            )}
          </form>
        )}

        {status.state === 'ready' && chosen === status.engine && (
          <SettingRow
            title="Test"
            hint={
              test
                ? `“${test.text}” in ${(test.millis / 1000).toFixed(1)} s`
                : 'Transcribes a short Russian sentence that comes with mahcode.'
            }
          >
            <Button disabled={busy} onClick={() => onAction({ type: 'test' })}>
              {busy && <Spinner />}
              Test
            </Button>
          </SettingRow>
        )}

        {!manage && (
          <div className="px-4 py-3.5 text-xs text-muted">
            To change the model, open these settings on the computer running mahcode or over a direct connection.
          </div>
        )}
      </SettingsGroup>
    </div>
  );
}

const problemText = (problem: unknown) =>
  (problem instanceof ApiError && problem.detail) || (problem as Error).message;

export function SpeechRecognitionSection({ api }: { api?: ApiClient }) {
  return (
    <div className="space-y-4">
      <SectionHeader
        title="Speech recognition"
        description="Turns speech into text on this computer, for voice messages from Telegram. Recordings of up to 5 minutes."
      />
      {api ? <SpeechSettingsPanel api={api} /> : <Notice>Connect to a server to set up speech recognition.</Notice>}
    </div>
  );
}

function SpeechSettingsPanel({ api }: { api: ApiClient }) {
  const [status, setStatus] = useState<SpeechStatus | null>(null);
  const [failure, setFailure] = useState<string | null>(null);
  const [test, setTest] = useState<SpeechTest | null>(null);
  const [busy, setBusy] = useState(false);
  // Bumped by actions so a status read started earlier cannot overwrite them.
  const version = useRef(0);

  const refresh = useCallback(async () => {
    const started = version.current;
    try {
      const next = await speechRecognitionApi(api).status();
      if (started === version.current) setStatus(next);
    } catch (problem) {
      if (started === version.current) setFailure(problemText(problem));
    }
  }, [api]);

  const interval = status?.state === 'downloading' ? 1_000 : 10_000;
  useEffect(() => {
    void refresh();
    const timer = setInterval(() => void refresh(), interval);
    return () => clearInterval(timer);
  }, [refresh, interval]);

  const onAction = async (action: SpeechAction) => {
    if (action.type === 'remove' && status?.state !== 'downloading' && !window.confirm('Delete the downloaded speech model?')) return;
    const client = speechRecognitionApi(api);
    version.current += 1;
    setBusy(true);
    setFailure(null);
    setTest(null);
    try {
      if (action.type === 'test') {
        setTest(await client.test());
      } else {
        const next = await (action.type === 'save'
          ? client.configure(action.settings)
          : action.type === 'download'
            ? client.download()
            : client.remove());
        version.current += 1;
        setStatus(next);
      }
    } catch (problem) {
      setFailure(problemText(problem));
    } finally {
      setBusy(false);
    }
  };

  if (!status?.state) {
    return failure ? (
      <Notice tone="danger">{failure}</Notice>
    ) : (
      <div className="flex items-center gap-2 text-xs text-muted">
        <Spinner className="h-3.5 w-3.5" /> Loading…
      </div>
    );
  }
  return <SpeechView status={status} busy={busy} failure={failure} test={test} onAction={(action) => void onAction(action)} />;
}
