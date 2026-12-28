import { CalendarClock } from 'lucide-react';
import type { ScheduledPing } from '../../lib/scheduledPing';
import { NoticeCard } from './NoticeCard';

export interface ScheduledPingCardProps {
  ping: ScheduledPing;
  time?: string | null;
  defaultExpanded?: boolean;
}

export function ScheduledPingCard({
  ping,
  time,
  defaultExpanded = false,
}: ScheduledPingCardProps) {
  return (
    <NoticeCard
      testId="scheduled-ping-card"
      bodyTestId="scheduled-ping-body"
      tone="ping"
      icon={<CalendarClock className="h-3.5 w-3.5 shrink-0" aria-hidden />}
      badge="Scheduled ping"
      title={ping.name}
      time={time}
      body={ping.body}
      expandLabel="Show full prompt"
      defaultExpanded={defaultExpanded}
    />
  );
}
