// Step 3: the first bot and where it works.

import { clsx } from 'clsx';
import { FolderOpen, Shuffle } from 'lucide-react';
import { useEffect, useState } from 'react';
import { listFolders } from '../../api/onboarding';
import type { WorkspaceHttpClient } from '../../api/workspacesHttp';
import { BotAvatar } from '../bots/BotAvatar';
import { MAX_BOT_NAME_CHARS } from '../bots/CreateBotDialog';
import { BOT_ANIMATED_AVATARS, BOT_AVATAR_FIRST_ID, resolveBotAvatar } from '../bots/botVisuals';
import { Button, Field, inputClass } from '../ui/primitives';
import { FolderBrowser } from './FolderBrowser';
import { EXAMPLES, PERSONAL_EXAMPLES, folderSlug, type Draft } from './setupModel';

const SHOWN_AVATARS = 6;

/** Says whether a typed folder can be used, once typing pauses. */
function useFolderNote(client: WorkspaceHttpClient, path: string) {
  const [note, setNote] = useState<{ text: string; bad: boolean } | null>(null);
  useEffect(() => {
    setNote(null);
    if (!path.trim()) return;
    let alive = true;
    const timer = setTimeout(() => {
      listFolders(client, path.trim())
        .then((listing) => {
          if (alive && !listing.git) {
            setNote({ text: 'This folder isn’t a git repository. Your bot can still work here; you just won’t see changes to review.', bad: false });
          }
        })
        .catch((e: Error) => alive && setNote({ text: e.message.replace(/^\d+ (bad request: )?/, ''), bad: true }));
    }, 400);
    return () => {
      alive = false;
      clearTimeout(timer);
    };
  }, [client, path]);
  return note;
}

export function BotStep({
  client,
  os = null,
  draft,
  onChange,
}: {
  client: WorkspaceHttpClient;
  /** The server's system, for the example paths. */
  os?: string | null;
  draft: Draft;
  onChange: (patch: Partial<Draft>) => void;
}) {
  const [browsing, setBrowsing] = useState(false);
  /** First avatar of the row; Shuffle moves it on. */
  const [from, setFrom] = useState(0);
  const note = useFolderNote(client, !draft.personal && draft.folder === 'existing' ? draft.path : '');
  const count = BOT_ANIMATED_AVATARS.length;
  const row = Array.from({ length: Math.min(SHOWN_AVATARS, count) }, (_, i) => (from + i) % count);
  const selected = resolveBotAvatar(draft.icon);

  return (
    <div className="space-y-3">
      <Field label="Name your bot">
        <input
          className={inputClass}
          value={draft.name}
          maxLength={MAX_BOT_NAME_CHARS}
          placeholder={draft.personal ? 'Sam’s assistant' : 'Release manager'}
          onChange={(e) => onChange({ name: e.target.value })}
          autoComplete="off"
        />
      </Field>

      <div role="radiogroup" aria-label="Bot avatar" className="flex flex-wrap items-center gap-2">
        {row.map((index) => {
          const icon = `avatar:${BOT_AVATAR_FIRST_ID + index}`;
          const robot = BOT_ANIMATED_AVATARS[index]!;
          const checked = selected.id === icon;
          return (
            <button
              key={icon}
              type="button"
              role="radio"
              aria-checked={checked}
              aria-label={robot.label}
              title={robot.label}
              onClick={() => onChange({ icon })}
              className={clsx(
                'bot-avatar-host h-12 w-12 rounded-xl focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent',
                checked ? 'ring-2 ring-accent ring-offset-2 ring-offset-bg' : 'opacity-80 hover:opacity-100',
              )}
            >
              <BotAvatar icon={icon} sizeClass="h-full w-full" className="border-0" idlePoses={false} />
            </button>
          );
        })}
        <Button variant="ghost" className="px-3" onClick={() => setFrom((from + SHOWN_AVATARS) % count)}>
          <Shuffle className="h-4 w-4" aria-hidden /> More
        </Button>
      </div>

      <Field label="What should it do?">
        <input
          className={inputClass}
          value={draft.purpose}
          maxLength={160}
          placeholder="One line is enough"
          onChange={(e) => onChange({ purpose: e.target.value })}
          autoComplete="off"
        />
      </Field>
      <div className="!mt-1.5 flex flex-wrap gap-1.5">
        {(draft.personal ? PERSONAL_EXAMPLES : EXAMPLES).map((example) => (
          <button
            key={example}
            type="button"
            onClick={() => onChange({ purpose: example })}
            className="min-h-[30px] rounded-full border border-border px-2.5 py-1 text-left text-xs text-muted hover:bg-raised hover:text-fg"
          >
            {example}
          </button>
        ))}
      </div>

      {draft.personal ? (
        <p className="text-sm text-muted">
          A personal bot helps you with things that aren’t one project. It gets its own folder in{' '}
          <code className="font-mono text-xs">mahcode-bots</code> in your home folder.
        </p>
      ) : (
        <fieldset className="space-y-1">
          <legend className="mb-1.5 text-sm font-medium">Project folder</legend>
          <label className="flex min-h-[30px] cursor-pointer items-center gap-2 text-sm">
            <input type="radio" name="setup-folder" checked={draft.folder === 'new'} onChange={() => onChange({ folder: 'new' })} className="accent-[rgb(var(--accent))]" />
            <span className="min-w-0">
              A new folder <span className="break-all font-mono text-xs text-muted">{os === 'windows' ? '~\\mahcode-projects\\' : '~/mahcode-projects/'}
              {folderSlug(draft.name)}</span>
            </span>
          </label>
          <label className="flex min-h-[30px] cursor-pointer items-center gap-2 text-sm">
            <input type="radio" name="setup-folder" checked={draft.folder === 'existing'} onChange={() => onChange({ folder: 'existing' })} className="accent-[rgb(var(--accent))]" />
            A folder I already have
          </label>
          {draft.folder === 'existing' && (
            <>
              <div className="flex gap-2">
                <input
                  className={inputClass}
                  aria-label="Folder path"
                  value={draft.path}
                  placeholder={os === 'windows' ? '~\\code\\my-app' : '~/code/my-app'}
                  onChange={(e) => onChange({ path: e.target.value })}
                  autoCapitalize="off"
                  autoCorrect="off"
                  spellCheck={false}
                />
                <Button onClick={() => setBrowsing(true)}>
                  <FolderOpen className="h-4 w-4" aria-hidden /> Browse
                </Button>
              </div>
              <p role="status" className={clsx('text-xs empty:hidden', note?.bad ? 'text-danger' : 'text-muted')}>
                {note?.text}
              </p>
            </>
          )}
        </fieldset>
      )}
      {browsing && (
        <FolderBrowser
          client={client}
          start={draft.path.trim()}
          onClose={() => setBrowsing(false)}
          onPick={(path) => {
            setBrowsing(false);
            onChange({ path });
          }}
        />
      )}
    </div>
  );
}
