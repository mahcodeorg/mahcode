import { Bot, MessageSquare } from 'lucide-react';
import { NoticeCard } from './NoticeCard';

export interface OriginMessageCardProps {
  kind: 'task' | 'message';
  badge?: string;
  originTitle?: string | null;
  originSessionId?: string;
  body: string;
  time?: string | null;
  onOpen?: () => void;
  defaultExpanded?: boolean;
}

/**
 * Bordered card for messages delivered from another session or automation
 * via `send_message` / `create_session`.
 */
export function OriginMessageCard({
  kind,
  badge: badgeOverride,
  originTitle,
  originSessionId,
  body,
  time,
  onOpen,
  defaultExpanded = false,
}: OriginMessageCardProps) {
  const displayTitle = originTitle?.trim() || 'another session';
  const badge = badgeOverride ?? (kind === 'task' ? 'Task from' : 'From session');
  const Icon = kind === 'task' ? Bot : MessageSquare;

  return (
    <NoticeCard
      testId="origin-message-card"
      bodyTestId="origin-message-body"
      tone="session"
      icon={<Icon className="h-3.5 w-3.5 shrink-0" aria-hidden />}
      badge={badge}
      title={displayTitle}
      time={time}
      onOpen={onOpen}
      openLabel={originSessionId ? `Open ${displayTitle}` : 'Open origin session'}
      body={body}
      expandLabel="Show full message"
      defaultExpanded={defaultExpanded}
    />
  );
}
