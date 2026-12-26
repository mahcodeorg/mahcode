import { useNow } from '../../../../lib/useNow';
import { clsx } from 'clsx';
import { useState } from 'react';
import {
  addContextItem,
  deleteContextItem,
  patchContextItem,
  updateBotContext,
  type BotContext,
  type BotContextItem,
  type PatchContextItem,
} from '../../../../api/botContext';
import { ApiError } from '../../../../api/errors';
import type { ApiClient } from '../../../../api/http';
import type { BotContextHandle } from '../../../../session/useBotContext';
import { Segmented } from '../../../ui/Segmented';
import { Sheet } from '../../../ui/Sheet';
import { Button, Spinner } from '../../../ui/primitives';
import { ContextHistory } from './ContextHistory';
import { ContextItemEditor, draftDirty, type ItemDraft } from './ContextItemEditor';
import { ContextItems } from './ContextItems';
import { historyText, plural, progressText, timeAgo } from './contextText';
import { SECTION_LABEL } from '../../../../api/utilityModels';
import { ErrorText, UtilitySettingsLink } from '../../../ui/ErrorText';

type Tab = 'items' | 'rendered' | 'history';

const TABS: { id: Tab; label: string }[] = [
  { id: 'items', label: 'Items' },
  { id: 'rendered', label: 'What the bot sees' },
  { id: 'history', label: 'History' },
];

function Rendered({ data }: { data: BotContext }) {
  const over = data.rendered_chars > data.budget_chars;
  const ratio = data.budget_chars > 0 ? Math.min(1, data.rendered_chars / data.budget_chars) : 0;
  return (
    <div className="space-y-2">
      <h3 className="text-sm font-medium text-fg">{data.building ? 'The page so far' : 'What the bot is given'}</h3>
      <p className="text-xs text-muted">
        {data.building
          ? 'The bot does not see this yet. It gets the page once its history has been read, from the next compaction.'
          : 'Updates from the chat reach the bot at its next compaction. Your edits go with its next message.'}
      </p>
      <p className={clsx('text-xs tabular-nums', over ? 'text-danger' : 'text-muted')}>
        {data.rendered_chars.toLocaleString()} of {data.budget_chars.toLocaleString()} characters
      </p>
      <div className="h-1.5 overflow-hidden rounded-full bg-fg/10">
        <div className={clsx('h-full rounded-full', over ? 'bg-danger' : 'bg-accent')} style={{ width: `${Math.round(ratio * 100)}%` }} />
      </div>
      {data.rendered ? (
        <pre className="whitespace-pre-wrap break-words rounded-lg border border-border bg-bg/60 p-3 font-mono text-xs leading-relaxed text-fg">
          {data.rendered}
        </pre>
      ) : (
        <p className="text-sm text-muted">{data.building ? 'Nothing on the page yet.' : 'The page is empty.'}</p>
      )}
    </div>
  );
}

/** The viewer: what a bot knows, what it is given, and how it got there. */
export function BotContextModal({
  api,
  botName,
  context,
  onClose,
}: {
  api: ApiClient;
  botName: string;
  context: BotContextHandle;
  onClose: () => void;
}) {
  const now = useNow();
  const { data, error, progress, refresh, revision } = context;
  const botId = context.botId as string;
  const [tab, setTab] = useState<Tab>('items');
  const [draft, setDraft] = useState<ItemDraft | null>(null);
  const [saving, setSaving] = useState(false);
  const [saveError, setSaveError] = useState<string | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);
  const [starting, setStarting] = useState(false);
  const [discarding, setDiscarding] = useState(false);

  const client = () => api.workspaceClient();
  const close = () => {
    // Escape, backdrop and swipe must not silently lose what was typed.
    if (draftDirty(draft)) setDiscarding(true);
    else onClose();
  };
  const edit = (next: ItemDraft | null) => {
    setSaveError(null);
    setDiscarding(false);
    setDraft(next);
  };

  const run = async (call: () => Promise<unknown>, onError: (message: string) => void): Promise<boolean> => {
    setSaving(true);
    setActionError(null);
    setSaveError(null);
    try {
      await call();
      refresh();
      return true;
    } catch (err) {
      onError((err as Error).message || 'Request failed');
      return false;
    } finally {
      setSaving(false);
    }
  };

  const save = async () => {
    if (!draft || saving || !draft.text.trim()) return;
    const { base, section } = draft;
    const text = draft.text.trim();
    // Send only what was changed here, so other fields keep the daemon's value.
    const patch: PatchContextItem = {};
    if (base && text !== base.text) patch.text = text;
    if (base && section !== base.section) patch.section = section;
    if (base && Object.keys(patch).length === 0) return edit(null);
    const ok = await run(
      () =>
        base
          ? patchContextItem(client(), botId, base.id, patch)
          : addContextItem(client(), botId, { section, text, pinned: draft.pinned }),
      setSaveError,
    );
    if (ok) edit(null);
  };

  const updateNow = async () => {
    setStarting(true);
    setActionError(null);
    try {
      await updateBotContext(client(), botId);
      context.markUpdating();
    } catch (err) {
      const conflict = err instanceof ApiError && err.status === 409;
      // Pressing it for a queued update only moves that one up.
      if (!(conflict && progress?.queued)) {
        setActionError(conflict ? 'An update is already running, or Bot Context is off.' : (err as Error).message);
      }
      refresh();
    } finally {
      setStarting(false);
    }
  };

  const startEdit = (item: BotContextItem) =>
    edit({ base: item, section: item.section, text: item.text, pinned: item.pinned });
  const editor = draft ? (
    <ContextItemEditor
      draft={draft}
      current={data?.items.find((item) => item.id === draft.base?.id)}
      busy={saving}
      error={saveError}
      onChange={setDraft}
      onSave={() => void save()}
      onCancel={() => edit(null)}
    />
  ) : null;

  return (
    <Sheet title="Bot Context" onClose={close} size="lg">
      <div className="min-h-[40dvh] space-y-3 pb-[var(--safe-bottom)]">
        {discarding ? (
          <div role="alertdialog" aria-label="Discard unsaved edit" className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-warn/40 bg-warn/10 px-3 py-2">
            <span className="text-sm text-fg">Discard your unsaved edit?</span>
            <span className="flex gap-2">
              <Button onClick={() => setDiscarding(false)}>Keep editing</Button>
              <Button variant="danger" onClick={onClose}>
                Discard
              </Button>
            </span>
          </div>
        ) : null}

        {!data ? (
          error ? (
            <div role="alert" className="space-y-2">
              <p className="text-sm text-danger">{error}</p>
              <Button onClick={refresh}>Retry</Button>
            </div>
          ) : (
            <p className="flex items-center gap-2 text-sm text-muted">
              <Spinner /> Loading Bot Context…
            </p>
          )
        ) : (
          <>
            <div className="flex flex-wrap items-center justify-between gap-2">
              <p className="min-w-0 text-xs text-muted">
                <span className="font-medium text-fg">{botName}</span>
                {data.updated_at === null ? ' · never updated' : ` · updated ${timeAgo(data.updated_at, now)}`}
                {` · ${plural(data.items.filter((item) => item.status === 'active').length, 'active item')}`}
              </p>
              <Button disabled={starting || (data.updating && !progress?.queued) || !data.enabled} onClick={() => void updateNow()}>
                Update now
              </Button>
            </div>
            {data.utility_missing ? (
              <p className="text-xs text-muted">
                Bot notes and shortening are off: no {SECTION_LABEL[data.utility_missing]} utility model is chosen.{' '}
                <UtilitySettingsLink label="Choose one" onOpen={onClose} />
              </p>
            ) : null}
            {data.building && !data.utility_missing ? (
              <p className="rounded-lg border border-accent/40 bg-accent/10 px-3 py-2 text-xs text-fg">
                Reading this bot’s history for the first time. The bot gets the page when that is done, from its next
                compaction.
                {historyText(data.read_messages, data.total_messages) ? (
                  <span className="mt-1 block tabular-nums">{historyText(data.read_messages, data.total_messages)}.</span>
                ) : null}
              </p>
            ) : null}
            {data.updating ? (
              <p role="status" className="flex items-center gap-2 text-xs text-accent">
                <Spinner className="h-3.5 w-3.5" />
                {progress?.stage ? `Updating · ${progressText(progress)}` : 'Updating…'}
              </p>
            ) : null}
            {data.pending_messages > 0 && !data.updating ? (
              <p className="rounded-lg bg-fg/[0.04] px-3 py-2 text-xs text-muted">
                {plural(data.pending_messages, 'new message')} not processed yet
              </p>
            ) : null}
            {data.last_error && data.updating ? (
              <p className="text-xs text-muted">Previous attempt failed, trying again.</p>
            ) : data.last_error ? (
              <p role="alert" className="break-words rounded-lg border border-danger/40 bg-danger/10 px-3 py-2 text-xs text-danger">
                Last update failed{data.last_failed_at === null ? '' : ` ${timeAgo(data.last_failed_at, now)}`}: {data.last_error}
              </p>
            ) : null}
            {error ? (
              <p role="alert" className="text-xs text-danger">
                Could not refresh: {error}
              </p>
            ) : null}
            {actionError ? (
              <p role="alert" className="text-xs text-danger">
                <ErrorText text={actionError} onOpen={onClose} />
              </p>
            ) : null}

            <Segmented label="Bot Context view" options={TABS} value={tab} onChange={setTab} />
            {tab !== 'rendered' ? (
              <p className="text-xs text-faint">
                {data.building ? 'Your edits are kept and reach the bot with the page.' : 'Edits reach the bot with its next message.'}
              </p>
            ) : null}

            {/* The open editor stays above the tabs' content, whatever is shown below. */}
            {editor}
            {tab === 'items' ? (
              <>
                {!draft ? (
                  <Button onClick={() => edit({ base: null, section: 'focus', text: '', pinned: true })}>Add item</Button>
                ) : null}
                {data.items.length === 0 ? (
                  <p className="text-sm text-muted">
                    {data.building
                      ? 'Nothing here yet. The page fills as the history is read.'
                      : data.updated_at === null
                      ? 'Nothing here yet. The page fills on the next background update, or use Update now.'
                      : 'The page is empty.'}
                  </p>
                ) : (
                  <ContextItems
                    items={data.items}
                    actions={{
                      busy: saving,
                      onEdit: startEdit,
                      onPatch: (item, patch) => void run(() => patchContextItem(client(), botId, item.id, patch), setActionError),
                      onDelete: (item) => void run(() => deleteContextItem(client(), botId, item.id), setActionError),
                    }}
                  />
                )}
              </>
            ) : null}
            {tab === 'rendered' ? <Rendered data={data} /> : null}
            {tab === 'history' ? <ContextHistory api={api} botId={botId} revision={revision} onUndone={refresh} /> : null}
          </>
        )}
      </div>
    </Sheet>
  );
}
