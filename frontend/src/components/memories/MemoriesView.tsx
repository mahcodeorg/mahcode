// Full-pane Memories tab view reusing the existing MemoryTab component
// (self-reflection settings, runs, and full create/search/edit/delete/pin/reject).

import { Brain, Menu } from 'lucide-react';
import type { ApiClient } from '../../api/http';
import type { ModelInfo, ProjectRecord } from '../../api/types';
import type { MahcodeSocket } from '../../api/ws';
import { MemoryTab } from '../settings/memory/MemoryTab';
import { IconButton } from '../ui/primitives';

export interface MemoriesViewProps {
  api?: ApiClient;
  socket?: MahcodeSocket;
  models?: ModelInfo[];
  projects?: ProjectRecord[];
  /** Optional mobile drawer trigger (shown only below the desktop breakpoint). */
  onOpenMenu?: () => void;
}

export function MemoriesView({
  api,
  socket,
  models = [],
  projects = [],
  onOpenMenu,
}: MemoriesViewProps) {
  return (
    <div className="flex min-h-0 flex-1 flex-col bg-surface" data-view="memories">
      <header className="flex h-12 shrink-0 items-center gap-2.5 border-b border-border bg-shell/60 px-4">
        {onOpenMenu ? (
          <IconButton label="Open menu" onClick={onOpenMenu} className="md:hidden">
            <Menu className="h-5 w-5" />
          </IconButton>
        ) : null}
        <Brain className="h-4 w-4 shrink-0 text-accent" aria-hidden />
        <div className="min-w-0 flex-1">
          <h1 className="truncate text-sm font-semibold text-fg">Memories</h1>
        </div>
      </header>

      <div className="scroll-thin min-h-0 flex-1 overflow-y-auto px-5 py-6 md:px-8">
        <div className="mx-auto w-full max-w-[820px] space-y-6">
          <p className="text-[13px] text-muted">
            Nightly self-reflection and the long-term memories agents carry across sessions.
          </p>
          <MemoryTab api={api} socket={socket} models={models} projects={projects} />
        </div>
      </div>
    </div>
  );
}
