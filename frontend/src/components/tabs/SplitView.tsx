import type { ReactNode } from 'react';
import { useRef, useState } from 'react';
import type { LayoutNode } from '../../api/uiState';
import { LAYOUT_LIMITS } from '../../api/uiState';

export interface SplitViewProps {
  node: LayoutNode;
  path?: readonly ('a' | 'b')[];
  renderGroup: (groupId: string) => ReactNode;
  onChangeRatio?: (path: readonly ('a' | 'b')[], ratio: number) => void;
}

/**
 * Recursive binary split-pane renderer (§5.3). Ratio updates fire only on
 * drag end so remote layout sync stays cheap (§4.7).
 */
export function SplitView({
  node,
  path = [],
  renderGroup,
  onChangeRatio,
}: SplitViewProps) {
  const containerRef = useRef<HTMLDivElement>(null);
  const [dragRatio, setDragRatio] = useState<number | null>(null);

  if (node.type === 'leaf') {
    return (
      <div className="flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden">
        {renderGroup(node.group_id)}
      </div>
    );
  }

  const isRow = node.dir === 'row';
  const ratio = dragRatio ?? node.ratio;
  const pctA = `${(ratio * 100).toFixed(2)}%`;

  function handlePointerDown(e: React.PointerEvent<HTMLDivElement>) {
    if (!onChangeRatio || !containerRef.current) return;
    e.preventDefault();
    const rect = containerRef.current.getBoundingClientRect();
    let latest = node.type === 'split' ? node.ratio : 0.5;

    const computeRatio = (clientX: number, clientY: number) => {
      const raw = isRow
        ? (clientX - rect.left) / Math.max(1, rect.width)
        : (clientY - rect.top) / Math.max(1, rect.height);
      return Math.max(LAYOUT_LIMITS.minRatio, Math.min(LAYOUT_LIMITS.maxRatio, raw));
    };

    const onMove = (ev: PointerEvent) => {
      latest = computeRatio(ev.clientX, ev.clientY);
      setDragRatio(latest);
    };
    const onUp = () => {
      window.removeEventListener('pointermove', onMove);
      window.removeEventListener('pointerup', onUp);
      setDragRatio(null);
      onChangeRatio(path, latest);
    };
    window.addEventListener('pointermove', onMove);
    window.addEventListener('pointerup', onUp);
  }

  return (
    <div
      ref={containerRef}
      className={`flex min-h-0 min-w-0 flex-1 overflow-hidden ${isRow ? 'flex-row' : 'flex-col'}`}
    >
      <div style={{ flexBasis: pctA }} className="flex min-h-0 min-w-0 shrink-0 grow-0 overflow-hidden">
        <SplitView
          node={node.a}
          path={[...path, 'a']}
          renderGroup={renderGroup}
          onChangeRatio={onChangeRatio}
        />
      </div>
      <div
        role="separator"
        aria-orientation={isRow ? 'vertical' : 'horizontal'}
        onPointerDown={handlePointerDown}
        className={[
          'shrink-0 bg-neutral-200 transition-colors hover:bg-neutral-400 dark:bg-white/[0.07] dark:hover:bg-neutral-500',
          isRow ? 'w-1 cursor-col-resize' : 'h-1 cursor-row-resize',
        ].join(' ')}
      />
      <div className="flex min-h-0 min-w-0 flex-1 overflow-hidden">
        <SplitView
          node={node.b}
          path={[...path, 'b']}
          renderGroup={renderGroup}
          onChangeRatio={onChangeRatio}
        />
      </div>
    </div>
  );
}
