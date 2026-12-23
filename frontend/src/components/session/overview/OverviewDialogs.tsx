import { useCallback, useEffect, useState } from 'react';
import type { Automation } from '../../../api/automationTypes';
import type { BotView } from '../../../api/bots';
import type { ApiClient } from '../../../api/http';
import type { SessionRecord } from '../../../api/types';
import type { FileChangeEntry } from '../../../session/overviewModel';
import type { BotOverviewActions } from './BotOverview';
import { BotScheduleModal } from './BotScheduleModal';
import { ManagedSessionsModal } from './ManagedSessionsModal';
import { FileDiffModal } from './OverviewCard';

/** A dialog opened from inside the Session Overview. */
export type OverviewDialog =
  | { kind: 'sessions' }
  | { kind: 'schedule'; editing: Automation | null; onSaved: (saved: Automation, isEdit: boolean) => void }
  | { kind: 'file'; file: FileChangeEntry };

/**
 * Open state for the overview's dialogs. It lives above the overview popover:
 * a dialog rendered inside it would sit underneath it, and be unmounted by the
 * first tap on the dialog (an "outside" tap to the popover).
 */
export function useOverviewDialog(sessionId: string) {
  const [dialog, setDialog] = useState<OverviewDialog | null>(null);
  useEffect(() => setDialog(null), [sessionId]);
  const closeDialog = useCallback(() => setDialog(null), []);
  return { dialog, setDialog, closeDialog };
}

export function OverviewDialogs({
  dialog,
  onClose,
  api,
  bot,
  botActions,
  managedSessions,
  onJumpToChange,
}: {
  dialog: OverviewDialog | null;
  onClose: () => void;
  api: ApiClient;
  bot: BotView | null;
  botActions?: BotOverviewActions;
  managedSessions: readonly SessionRecord[];
  onJumpToChange: (callId: string) => void;
}) {
  if (!dialog) return null;
  if (dialog.kind === 'file') {
    return <FileDiffModal file={dialog.file} onClose={onClose} onJumpToChange={onJumpToChange} />;
  }
  if (!bot) return null;
  if (dialog.kind === 'sessions') {
    return (
      <ManagedSessionsModal
        open
        sessions={managedSessions}
        botName={bot.name}
        onOpenSession={botActions?.onOpenSession}
        onStopSession={botActions?.onStopSession}
        onClose={onClose}
      />
    );
  }
  return (
    <BotScheduleModal
      open
      api={api}
      botId={bot.id}
      projectId={bot.project_id}
      editing={dialog.editing}
      onSaved={dialog.onSaved}
      onClose={onClose}
    />
  );
}
