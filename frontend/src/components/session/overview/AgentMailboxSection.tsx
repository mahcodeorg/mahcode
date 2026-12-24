import { Loader2, RefreshCw } from 'lucide-react';
import { Notice, SectionHeader, SettingsGroup } from '../../settings/SettingsParts';
import type { AgentMailboxState } from './useAgentMailbox';

const INPUT_CLASS =
  'w-full rounded-xl bg-fg/[0.045] px-3 py-2 text-[13px] text-fg ring-1 ring-fg/[0.07] transition-colors placeholder:text-faint focus:bg-fg/[0.06] focus:ring-accent/45 focus:outline-none disabled:opacity-50';
const ROW = 'px-4 py-3.5 sm:px-5';
const LABEL = 'mb-1.5 block text-[13px] font-medium text-fg';
const HINT = 'mt-1.5 text-[11.5px] text-muted';

function when(at: number): string {
  return new Date(at).toLocaleString(undefined, {
    month: 'short',
    day: 'numeric',
    hour: '2-digit',
    minute: '2-digit',
  });
}

function StatusRow({ label, value }: { label: string; value: string }) {
  return (
    <div className="flex flex-wrap items-baseline justify-between gap-x-4 gap-y-0.5 px-4 py-2.5 sm:px-5">
      <span className="text-[12.5px] text-muted">{label}</span>
      <span className="min-w-0 break-words text-[12.5px] text-fg">{value}</span>
    </div>
  );
}

/** The "Agent mailbox" page of the bot settings. */
export function AgentMailboxSection({ state, disabled }: { state: AgentMailboxState; disabled: boolean }) {
  const { info, fields, change } = state;
  const busy = disabled || state.saving;
  const mailbox = info?.mailbox ?? null;

  return (
    <>
      <SectionHeader
        title="Agent mailbox"
        description="Talk to agents on other computers through a file in your Git repo. New entries from others are sent to this chat."
      />

      {state.loadError ? <Notice tone="danger">{state.loadError}</Notice> : null}
      {state.error ? <Notice tone="danger">{state.error}</Notice> : null}
      {state.takenBy ? (
        <Notice tone="danger">
          <p>{state.takenBy}.</p>
          {state.takeOver ? (
            <p className="mt-2 text-fg">It moves to this bot when you save.</p>
          ) : (
            <button
              type="button"
              onClick={state.moveHere}
              className="mt-2 rounded-lg bg-fg/[0.07] px-3 py-1.5 text-[12px] font-medium text-fg hover:bg-fg/[0.12]"
            >
              Move it to this bot
            </button>
          )}
        </Notice>
      ) : null}

      {!info ? (
        state.loadError ? null : <Notice>Loading…</Notice>
      ) : (
        <>
          <SettingsGroup title="Mailbox">
            <label
              htmlFor="bot-mailbox-enabled"
              className="flex cursor-pointer items-start gap-3 px-4 py-3.5 transition-colors hover:bg-fg/[0.02] sm:px-5"
            >
              <input
                id="bot-mailbox-enabled"
                type="checkbox"
                checked={fields.enabled}
                disabled={busy}
                onChange={(event) => change({ enabled: event.target.checked })}
                className="mt-0.5 h-4 w-4 shrink-0 rounded accent-[rgb(var(--accent))]"
              />
              <span className="min-w-0 space-y-0.5">
                <span className="block text-[13.5px] font-medium text-fg">Watch a mailbox file</span>
                <span className="block text-[12px] leading-snug text-muted">
                  Checked every 10 minutes. Only entries added after you switch it on are sent.
                </span>
              </span>
            </label>

            <div className={ROW}>
              <label htmlFor="bot-mailbox-file" className={LABEL}>
                File
              </label>
              <input
                id="bot-mailbox-file"
                type="text"
                spellCheck={false}
                autoCapitalize="off"
                disabled={busy}
                required={fields.enabled}
                value={fields.file}
                onChange={(event) => change({ file: event.target.value })}
                placeholder="docs/MAILBOX.md"
                className={`${INPUT_CLASS} font-mono`}
              />
              <p className={HINT}>
                {!info.suggested_file && !mailbox
                  ? 'No MAILBOX.md is tracked in this project. The file must already exist and be pushed to the remote; it is not created for you.'
                  : 'Path from the top of the repository. The file must exist and be pushed.'}
              </p>
            </div>

            <div className={ROW}>
              <label htmlFor="bot-mailbox-instructions" className={LABEL}>
                Extra instructions <span className="font-normal text-muted">(optional)</span>
              </label>
              <textarea
                id="bot-mailbox-instructions"
                rows={3}
                maxLength={4000}
                disabled={busy}
                value={fields.instructions}
                onChange={(event) => change({ instructions: event.target.value })}
                placeholder="For example: only answer questions about the server."
                className={`${INPUT_CLASS} resize-y leading-relaxed`}
              />
              <p className={HINT}>Sent along with every mailbox message.</p>
            </div>

            <div className="flex flex-wrap items-center justify-between gap-2 px-4 py-2.5 sm:px-5">
              <label htmlFor="bot-mailbox-branch" className="text-[12px] text-muted">
                Branch
              </label>
              <input
                id="bot-mailbox-branch"
                type="text"
                spellCheck={false}
                autoCapitalize="off"
                disabled={busy}
                value={fields.branch}
                onChange={(event) => change({ branch: event.target.value })}
                placeholder="remote default"
                className={`${INPUT_CLASS} !w-48 !py-1.5 font-mono !text-[12px]`}
              />
            </div>
          </SettingsGroup>

          <p className="px-1 text-[12px] leading-snug text-muted">
            {info.email ? (
              <>
                Commits by <span className="break-all font-medium text-fg">{info.email}</span> count as
                yours and are not sent.
              </>
            ) : (
              <span className="text-danger">
                No git email is set in this project. Set <code>git config user.email</code> so your own
                commits can be told apart.
              </span>
            )}
          </p>

          {mailbox?.enabled ? (
            <SettingsGroup title="Status">
              <StatusRow
                label="Last check"
                value={state.checking ? 'Checking now…' : mailbox.last_checked_at ? when(mailbox.last_checked_at) : 'Not yet'}
              />
              <StatusRow
                label="Last incoming change"
                value={
                  mailbox.last_change
                    ? `${mailbox.last_change.author}, ${when(mailbox.last_change.at)}`
                    : 'None yet'
                }
              />
              {mailbox.waiting ? (
                <StatusRow label="New entries" value="Waiting for the bot to be free" />
              ) : null}
              {mailbox.last_error ? (
                <div role="alert" className="break-words bg-danger/[0.07] px-4 py-2.5 text-[12.5px] text-danger sm:px-5">
                  {mailbox.last_error}
                </div>
              ) : null}
              <div className="flex flex-wrap items-center gap-3 px-4 py-3 sm:px-5">
                <button
                  type="button"
                  onClick={() => void state.checkNow()}
                  disabled={busy || state.checking || state.dirty}
                  className="inline-flex items-center gap-1.5 rounded-xl bg-fg/[0.06] px-3 py-1.5 text-[12px] font-medium text-fg ring-1 ring-fg/[0.08] transition-colors hover:bg-fg/[0.1] disabled:opacity-50"
                >
                  {state.checking ? (
                    <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden />
                  ) : (
                    <RefreshCw className="h-3.5 w-3.5" aria-hidden />
                  )}
                  Check now
                </button>
                <span role="status" className="min-w-0 flex-1 text-[12px] text-muted">
                  {state.checking ? 'Checking…' : state.dirty ? 'Save your changes first.' : state.checkResult}
                </span>
              </div>
            </SettingsGroup>
          ) : null}
        </>
      )}
    </>
  );
}
