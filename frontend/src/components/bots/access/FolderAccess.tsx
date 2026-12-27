// Settings, under "Locked to its folder": the folders a bot can use and who
// sends its requests to the owner. Changes here apply at once.

import { clsx } from 'clsx';
import { Folder, FolderPlus, Send, X } from 'lucide-react';
import { useState, type FormEvent } from 'react';
import type { BotAccess, SendOption } from '../../../api/access';
import type { ApiClient } from '../../../api/http';
import type { MahcodeSocket } from '../../../api/ws';
import { useBotAccess, type BotAccessState } from '../../../hooks/useBotAccess';
import { exampleFolder } from '../../../lib/paths';
import { useServerOs } from '../../../lib/useServerOs';
import { BotAvatar } from '../BotAvatar';
import { AccessCards } from './AccessCards';
import { FolderPath } from './FolderPath';

export const DEFAULT_SENDER = 'System Telegram bot';

const SMALL =
  'inline-flex min-h-[32px] touch:min-h-[44px] items-center justify-center gap-1.5 rounded-lg px-3 text-[12px] font-medium focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent disabled:opacity-50';

const HEADING = 'text-[11px] font-semibold uppercase tracking-[0.06em] text-muted/85';

function AddFolder({ state, example }: { state: BotAccessState; example: string }) {
  const [open, setOpen] = useState(false);
  const [path, setPath] = useState('');
  const [write, setWrite] = useState(false);
  const close = () => {
    setOpen(false);
    setPath('');
    setWrite(false);
  };
  if (!open) {
    return (
      <button type="button" onClick={() => setOpen(true)} className={clsx(SMALL, 'border border-border text-fg hover:bg-fg/5')}>
        <FolderPlus className="h-3.5 w-3.5" aria-hidden />
        Add folder
      </button>
    );
  }
  const submit = async (event?: FormEvent) => {
    event?.preventDefault();
    if (path.trim() && (await state.act((api) => api.add(path.trim(), write)))) close();
  };
  // Not a <form>: the settings dialog already is one.
  return (
    <div role="group" aria-label="Add a folder" className="space-y-2.5 rounded-xl border border-border p-2.5">
      <label className="block space-y-1">
        <span className="text-[11px] font-medium text-muted">Folder path</span>
        <input
          type="text"
          autoFocus
          value={path}
          onChange={(event) => setPath(event.target.value)}
          onKeyDown={(event) => {
            if (event.key === 'Enter') void submit(event);
          }}
          placeholder={example}
          spellCheck={false}
          autoCapitalize="off"
          className="w-full rounded-lg border border-input-border bg-surface px-2.5 py-2 text-[13px] text-fg placeholder:text-faint focus:border-accent/70 focus:outline-none"
        />
      </label>
      <fieldset className="flex flex-wrap gap-x-4 gap-y-1">
        <legend className="sr-only">What it may do</legend>
        {[
          [false, 'Read only'],
          [true, 'Read and change'],
        ].map(([value, label]) => (
          <label key={String(label)} className="flex min-h-[32px] cursor-pointer items-center gap-2 text-[12.5px] text-fg">
            <input
              type="radio"
              name="folder-access"
              checked={write === value}
              onChange={() => setWrite(value as boolean)}
              className="accent-[rgb(var(--accent))]"
            />
            {label}
          </label>
        ))}
      </fieldset>
      <div className="flex flex-wrap gap-2">
        <button
          type="button"
          disabled={state.busy || !path.trim()}
          onClick={() => void submit()}
          className={clsx(SMALL, 'bg-accent text-accent-fg hover:bg-accent/90')}
        >
          Add
        </button>
        <button type="button" onClick={close} className={clsx(SMALL, 'text-muted hover:bg-fg/5 hover:text-fg')}>
          Cancel
        </button>
      </div>
    </div>
  );
}

function Folders({ access, state, example }: { access: BotAccess; state: BotAccessState; example: string }) {
  return (
    <div className="space-y-2">
      <h4 className={HEADING}>Folders it can use</h4>
      <ul aria-label="Folders it can use" className="divide-y divide-border/60 rounded-xl border border-border/60">
        {access.folder ? (
          <li className="flex items-start gap-2.5 px-3 py-2.5">
            <Folder className="mt-0.5 h-4 w-4 shrink-0 text-accent" aria-hidden />
            <span className="min-w-0 flex-1 space-y-0.5">
              <FolderPath path={access.folder} />
              <span className="block text-[11px] text-faint">Its own folder</span>
            </span>
          </li>
        ) : null}
        {access.folders.map((folder) => (
          <li key={folder.id} className="flex items-start gap-2.5 px-3 py-2.5">
            <Folder className="mt-0.5 h-4 w-4 shrink-0 text-muted" aria-hidden />
            <span className="min-w-0 flex-1 space-y-0.5">
              <FolderPath path={folder.path} />
              <span className="block text-[11px] text-faint">{folder.write ? 'Read and change' : 'Read only'}</span>
              {folder.available ? null : (
                <span className="block text-[11px] leading-snug text-warn">
                  Not working: the folder moved or changed. Add it again.
                </span>
              )}
            </span>
            <button
              type="button"
              aria-label={`Remove ${folder.path}`}
              title="Remove"
              disabled={state.busy}
              onClick={() => void state.act((api) => api.remove(folder.id))}
              className="inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-lg text-muted hover:bg-danger/10 hover:text-danger focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent disabled:opacity-50 touch:h-11 touch:w-11"
            >
              <X className="h-4 w-4" aria-hidden />
            </button>
          </li>
        ))}
      </ul>
      <AddFolder state={state} example={example} />
    </div>
  );
}

function Choice({
  option,
  checked,
  disabled,
  onChoose,
}: {
  option: SendOption | null;
  checked: boolean;
  disabled: boolean;
  onChoose: () => void;
}) {
  return (
    <label
      className={clsx(
        'flex min-h-[44px] min-w-0 cursor-pointer items-center gap-2.5 rounded-xl border px-2.5 py-1.5 has-[:focus-visible]:ring-2 has-[:focus-visible]:ring-accent',
        checked ? 'border-accent/60 bg-accent/[0.07]' : 'border-border/60 hover:bg-fg/[0.04]',
      )}
    >
      <input type="radio" name="access-sender" checked={checked} disabled={disabled} onChange={onChoose} className="sr-only" />
      {option ? (
        <BotAvatar icon={option.icon} sizeClass="h-7 w-7" roundedClass="rounded-lg" animate={false} />
      ) : (
        <span className="flex h-7 w-7 shrink-0 items-center justify-center rounded-lg bg-fg/[0.07]">
          <Send className="h-3.5 w-3.5 text-muted" aria-hidden />
        </span>
      )}
      <span className="min-w-0 flex-1">
        <span className="block truncate text-[12.5px] font-medium text-fg">{option?.name ?? DEFAULT_SENDER}</span>
        <span className="block truncate text-[11px] text-faint">
          {option ? (option.kind === 'personal' ? 'Personal bot' : 'Project bot') : 'Default'}
        </span>
      </span>
      <span
        aria-hidden
        className={clsx('h-3.5 w-3.5 shrink-0 rounded-full border', checked ? 'border-[4px] border-accent' : 'border-border')}
      />
    </label>
  );
}

function Sender({ access, state }: { access: BotAccess; state: BotAccessState }) {
  const choose = (botId: string | null) => void state.act((api) => api.sendTo(botId));
  return (
    <fieldset className="space-y-2">
      <legend className={clsx(HEADING, 'mb-2')}>Send access requests to</legend>
      <div className="grid gap-2 sm:grid-cols-2">
        <Choice option={null} checked={access.send_to === null} disabled={state.busy} onChoose={() => choose(null)} />
        {access.send_options.map((option) => (
          <Choice
            key={option.bot_id}
            option={option}
            checked={access.send_to === option.bot_id}
            disabled={state.busy}
            onChoose={() => choose(option.bot_id)}
          />
        ))}
      </div>
      <p className="text-[11px] leading-snug text-muted">
        Whoever is paired with the bot you choose can allow or deny.
      </p>
      {!access.telegram && access.send_to === null ? (
        <p className="text-[11px] leading-snug text-warn">
          The system Telegram bot isn’t connected, so requests show in this app only.
        </p>
      ) : null}
    </fieldset>
  );
}

export function FolderAccess({
  api,
  botId,
  botName,
  botIcon,
  socket,
}: {
  api: ApiClient;
  botId: string;
  botName: string;
  botIcon: string;
  socket?: MahcodeSocket;
}) {
  const state = useBotAccess(api, botId, socket);
  const os = useServerOs(api);
  if (!state.access) return null;
  return (
    <div className="space-y-4 pt-3">
      <AccessCards bot={{ name: botName, icon: botIcon }} state={{ ...state, access: onlyWaiting(state.access) }} />
      <Folders access={state.access} state={state} example={exampleFolder(os, 'Documents', 'family')} />
      <Sender access={state.access} state={state} />
      {state.error ? (
        <p role="alert" className="text-[11.5px] text-danger">
          {state.error}
        </p>
      ) : null}
    </div>
  );
}

function onlyWaiting(access: BotAccess): BotAccess {
  return { ...access, requests: access.requests.filter((request) => request.status === 'pending') };
}
