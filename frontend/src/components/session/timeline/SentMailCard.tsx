import { createContext, useContext } from 'react';
import type { TranscriptItem } from '../../../session/state';
import { BotDirectoryContext } from '../../bots/botDirectory';
import { TranscriptSessionContext } from '../ImagePreviews';
import { BotMailCard } from './BotMailCard';
import { mailInTurn } from './mailSegments';
import type { SentMail } from './sentMail';

/** The session whose mail started the turn, so an answer to it can say so. */
export const ReplyToContext = createContext<string | null>(null);
export const OpenSenderContext = createContext<((sessionId: string) => void) | undefined>(undefined);

export function SentMailCard({ mail, startedAt }: { mail: SentMail; startedAt?: number }) {
  const replyTo = useContext(ReplyToContext);
  const openSession = useContext(OpenSenderContext);
  const { sessionId } = mail;
  return (
    <BotMailCard
      mail={mail}
      sent={{ state: mail.state, error: mail.error, reply: Boolean(sessionId) && sessionId === replyTo }}
      time={startedAt ? new Date(startedAt).toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' }) : undefined}
      onOpen={openSession && sessionId ? () => openSession(sessionId) : undefined}
    />
  );
}

/** The mail of a folded turn; open turns show each card where it was sent. */
export function FoldedSentMail({ items }: { items: TranscriptItem[] }) {
  const bots = useContext(BotDirectoryContext);
  const sessionId = useContext(TranscriptSessionContext);
  return mailInTurn(items, bots, sessionId).map(({ card, mail }) => (
    <SentMailCard key={card.callId} mail={mail} startedAt={card.startedAt ?? card.calledAt} />
  ));
}
