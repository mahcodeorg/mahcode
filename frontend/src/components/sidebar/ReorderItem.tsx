import { clsx } from 'clsx';
import type { DragEvent, ReactNode } from 'react';
import { WORKSPACE_DRAG_TYPE } from '../../sidebar/workspaceOrder';
import { ReorderDropLine } from './DropLine';
import type { useDragReorder } from './useDragReorder';

export type DragReorder = ReturnType<typeof useDragReorder>;

/** Props for the part of a workspace a drag starts from. */
export function workspaceDragHandle(drag: DragReorder | undefined, id: string) {
  if (!drag) return {};
  const { onDragStart, onDragEnd } = drag.itemProps(id);
  return {
    draggable: true,
    onDragStart: (e: DragEvent) => {
      e.stopPropagation();
      e.dataTransfer.setData(WORKSPACE_DRAG_TYPE, id);
      e.dataTransfer.effectAllowed = 'move';
      onDragStart();
    },
    onDragEnd,
  };
}

/** A workspace's place in its list: the drop target and the line showing it. */
export function ReorderItem({ drag, id, children }: { drag?: DragReorder; id: string; children: ReactNode }) {
  if (!drag) return <>{children}</>;
  const { onDragOver, onDragLeave, onDrop } = drag.itemProps(id);
  const place = drag.dropPlace(id);
  return (
    <div
      data-reorder-id={id}
      className={clsx('relative', drag.dragId === id && 'opacity-50')}
      onDragOver={onDragOver}
      onDragLeave={onDragLeave}
      onDrop={onDrop}
    >
      {place ? <ReorderDropLine place={place} /> : null}
      {children}
    </div>
  );
}
