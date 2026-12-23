// The Bots view order: moves show at once, are saved one batch at a time, and
// are rolled back when the save fails.

import { useCallback, useRef, useState } from 'react';
import { BOT_ORDER_MAX_ITEMS } from '../api/uiState';
import { applyMove, fullOrder, type OrderMove } from '../sidebar/order';

interface PendingMove {
  move: OrderMove;
  /** Every bot this client knew, in creation order. */
  known: readonly string[];
}

export interface BotOrderStore {
  botOrder: string[];
  writeBotOrder: (compute: (current: string[]) => string[]) => Promise<void>;
}

export function replayMoves(saved: readonly string[], pending: readonly PendingMove[]): string[] {
  return pending.reduce(
    (order, { move, known }) => applyMove(fullOrder(order, known, BOT_ORDER_MAX_ITEMS), move),
    [...saved],
  );
}

export function useBotOrder(store: BotOrderStore, onError: (message: string) => void) {
  const [pending, setPending] = useState<readonly PendingMove[]>([]);
  const queue = useRef<PendingMove[]>([]);
  const saving = useRef(false);
  const { writeBotOrder } = store;

  const save = useCallback(async () => {
    if (saving.current) return;
    saving.current = true;
    try {
      while (queue.current.length > 0) {
        const batch = [...queue.current];
        await writeBotOrder((saved) => replayMoves(saved, batch));
        queue.current = queue.current.slice(batch.length);
        setPending(queue.current);
      }
    } catch (err) {
      queue.current = [];
      setPending([]);
      onError(`Could not save the bot order: ${(err as Error).message || 'unknown error'}`);
    } finally {
      saving.current = false;
    }
  }, [writeBotOrder, onError]);

  const moveBot = useCallback(
    (move: OrderMove, known: readonly string[]) => {
      queue.current = [...queue.current, { move, known }];
      setPending(queue.current);
      void save();
    },
    [save],
  );

  const order = pending.length > 0 ? replayMoves(store.botOrder, pending) : store.botOrder;
  return { order, moveBot };
}
