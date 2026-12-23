import { ArrowDown, ArrowUp } from 'lucide-react';
import { MenuItem } from '../ui/Menu';
import { PointMenu } from './PointMenu';
import type { MenuPoint } from './sidebarActions';

/** "Move up" / "Move down" menu items, for touch and keyboard reordering. */
export function ReorderItems({ onUp, onDown }: { onUp?: () => void; onDown?: () => void }) {
  return (
    <>
      <MenuItem icon={<ArrowUp className="h-4 w-4" />} disabled={!onUp} onSelect={() => onUp?.()}>
        Move up
      </MenuItem>
      <MenuItem icon={<ArrowDown className="h-4 w-4" />} disabled={!onDown} onSelect={() => onDown?.()}>
        Move down
      </MenuItem>
    </>
  );
}

export function ReorderMenu({
  at,
  label,
  onClose,
  ...items
}: {
  at: MenuPoint;
  label: string;
  onClose: () => void;
  onUp?: () => void;
  onDown?: () => void;
}) {
  return (
    <PointMenu at={at} label={label} onClose={onClose}>
      <ReorderItems {...items} />
    </PointMenu>
  );
}
