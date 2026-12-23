import { useState, type DragEvent } from 'react';
import type { OrderMove } from '../../sidebar/order';

/**
 * Native drag reordering of a vertical list. The draggable inside each item sets
 * its own drag data; this tracks which item moves and where it would land.
 */
export function useDragReorder({
  ids,
  onMove,
  canDrop,
}: {
  /** Item ids in the order shown. */
  ids: readonly string[];
  onMove: (move: OrderMove) => void;
  /** Narrows the targets an item may be dropped beside. */
  canDrop?: (dragId: string, targetId: string) => boolean;
}) {
  const [dragId, setDragId] = useState<string | null>(null);
  const [drop, setDrop] = useState<OrderMove | null>(null);

  const reset = () => {
    setDragId(null);
    setDrop(null);
  };

  /** The move a drop here would make; null when it would change nothing. */
  const moveAt = (targetId: string, event: DragEvent<HTMLElement>): OrderMove | null => {
    if (dragId === null || dragId === targetId || (canDrop && !canDrop(dragId, targetId))) return null;
    const rect = event.currentTarget.getBoundingClientRect();
    const place = event.clientY < rect.top + rect.height / 2 ? 'before' : 'after';
    const beside = ids.indexOf(targetId) + (place === 'before' ? -1 : 1);
    return ids[beside] === dragId ? null : { id: dragId, targetId, place };
  };

  return {
    dragId,
    /** Where the dragged item would land, for the drop line. */
    dropPlace: (id: string): OrderMove['place'] | null => (drop?.targetId === id ? drop.place : null),
    itemProps: (id: string) => ({
      onDragStart: () => setDragId(id),
      onDragEnd: reset,
      onDragOver: (event: DragEvent<HTMLElement>) => {
        if (dragId === null) return;
        const move = moveAt(id, event);
        setDrop(move);
        if (!move) return;
        event.preventDefault();
        event.stopPropagation();
        event.dataTransfer.dropEffect = 'move';
      },
      onDragLeave: (event: DragEvent<HTMLElement>) => {
        if (!event.currentTarget.contains(event.relatedTarget as Node | null)) {
          setDrop((current) => (current?.targetId === id ? null : current));
        }
      },
      onDrop: (event: DragEvent<HTMLElement>) => {
        const move = moveAt(id, event);
        reset();
        if (!move) return;
        event.preventDefault();
        event.stopPropagation();
        onMove(move);
      },
    }),
  };
}
