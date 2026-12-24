import { ArrowDown, ArrowUp } from 'lucide-react';
import { MenuItem } from '../ui/Menu';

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
