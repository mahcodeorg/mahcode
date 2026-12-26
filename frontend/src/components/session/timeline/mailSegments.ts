import type { BotView } from '../../../api/bots';
import type { ToolCard, TranscriptItem } from '../../../session/state';
import { groupToolCards } from '../tools/QuietToolGroup';
import { sentMail, type SentMail } from './sentMail';

type MailSegment = { kind: 'mail'; card: ToolCard; mail: SentMail };

/** `groupToolCards`, with sent mail standing on its own between the groups. */
export function toolSegmentsWithMail(
  tools: ToolCard[],
  bots: readonly BotView[],
  sessionId: string | null,
): (ReturnType<typeof groupToolCards>[number] | MailSegment)[] {
  const segments: (ReturnType<typeof groupToolCards>[number] | MailSegment)[] = [];
  let run: ToolCard[] = [];
  for (const card of tools) {
    const mail = sentMail(card, bots, sessionId);
    if (!mail) {
      run.push(card);
      continue;
    }
    segments.push(...groupToolCards(run), { kind: 'mail', card, mail });
    run = [];
  }
  segments.push(...groupToolCards(run));
  return segments;
}

/** The mail sent within a turn, in order: what stays in sight when it is folded. */
export function mailInTurn(items: TranscriptItem[], bots: readonly BotView[], sessionId: string | null): MailSegment[] {
  return items.flatMap((item) =>
    item.kind === 'assistant'
      ? item.tools.flatMap((card) => {
          const mail = sentMail(card, bots, sessionId);
          return mail ? [{ kind: 'mail' as const, card, mail }] : [];
        })
      : [],
  );
}
