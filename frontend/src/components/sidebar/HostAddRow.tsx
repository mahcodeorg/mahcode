import { Plus, QrCode, Settings2 } from 'lucide-react';

const BTN = 'flex h-6 items-center gap-1 rounded px-1.5 text-[11px] text-muted transition-colors hover:bg-fg/10 hover:text-fg';

/** Server management entry points once the tab strip is retired (host headers shown). */
export function HostAddRow({ onAdd, onPair, onManage }: { onAdd: () => void; onPair: () => void; onManage: () => void }) {
  return (
    <div className="flex shrink-0 items-center gap-1 border-t border-border px-2 py-1" aria-label="Servers">
      <button type="button" onClick={onAdd} className={BTN}>
        <Plus size={12} /> Add server
      </button>
      <button type="button" onClick={onPair} className={BTN}>
        <QrCode size={12} /> Pair
      </button>
      <button type="button" onClick={onManage} className={BTN} title="Manage servers">
        <Settings2 size={12} />
      </button>
    </div>
  );
}
