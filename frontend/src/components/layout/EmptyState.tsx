import { Bot, Menu, MessageSquarePlus } from 'lucide-react';
import type { ReactNode } from 'react';
import { MahcodeLogo } from '../ui/MahcodeLogo';
import { Button, IconButton } from '../ui/primitives';

/** Main pane when no session is open: menu buttons, an optional notice, and "New session". */
export function EmptyState({
  notice,
  onMenu,
  onExpand,
  onNew,
  onCreateBot,
}: {
  notice?: ReactNode;
  onMenu: () => void;
  onExpand?: () => void;
  onNew: () => void;
  /** Offered while there are no bots. */
  onCreateBot?: () => void;
}) {
  return (
    <div className="flex flex-1 flex-col">
      <div className="pt-safe flex items-center px-2 lg:hidden">
        <IconButton label="Open menu" onClick={onMenu}>
          <Menu className="h-5 w-5" />
        </IconButton>
      </div>
      {onExpand && (
        <div className="hidden px-2 pt-2 lg:block">
          <IconButton label="Show sidebar" onClick={onExpand}>
            <Menu className="h-5 w-5" />
          </IconButton>
        </div>
      )}
      {notice}
      <div className="mahcode-hero-enter flex flex-1 flex-col items-center justify-center gap-4 px-6 text-center">
        <MahcodeLogo size={60} className="mb-1" />
        <p className="text-lg font-medium tracking-tight">What are we building?</p>
        <p className="max-w-sm text-sm text-muted">
          {onCreateBot
            ? 'Start with a bot: it looks after your work and remembers what you tell it.'
            : 'Pick a session from the list or start a new one in a project.'}
        </p>
        <div className="flex flex-wrap justify-center gap-2">
          {onCreateBot && (
            <Button variant="primary" onClick={onCreateBot}>
              <Bot className="h-4 w-4" /> Create your first bot
            </Button>
          )}
          <Button variant={onCreateBot ? 'secondary' : 'primary'} onClick={onNew}>
            <MessageSquarePlus className="h-4 w-4" /> New session
          </Button>
        </div>
      </div>
    </div>
  );
}
