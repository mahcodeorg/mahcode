// Main-pane Automations view: list, detail + runs, and the editor, selected
// by the `#/automations…` hash route. Full screen on phones (the sidebar is
// a drawer there), like a session.

import { ArrowLeft, Plus } from 'lucide-react';
import { useMemo, useState } from 'react';
import type { Automation } from '../../api/automationTypes';
import type { ApiClient } from '../../api/http';
import type { ModelInfo, ProjectRecord } from '../../api/types';
import type { MahcodeSocket } from '../../api/ws';
import { duplicateForm, emptyForm, formFromAutomation } from '../../lib/automations/editorForm';
import type { AutomationRoute } from '../../lib/automations/route';
import { browserTimeZone } from '../../lib/automations/zonedTime';
import { Button, IconButton } from '../ui/primitives';
import { AutomationDetail } from './AutomationDetail';
import { AutomationEditor } from './AutomationEditor';
import { AutomationList } from './AutomationList';
import { AutomationMenuButton, DeleteAutomationDialog, PaneHeader, type AutomationActions } from './parts';
import type { AutomationsModel } from './useAutomations';

export function AutomationsView({
  api,
  socket,
  route,
  model,
  projects,
  models,
  defaultProjectId,
  navigate,
  onOpenSession,
  onOpenMenu,
  onExpandSidebar,
}: {
  api: ApiClient;
  socket: MahcodeSocket;
  route: AutomationRoute;
  model: AutomationsModel;
  projects: ProjectRecord[];
  models: ModelInfo[];
  /** Preselected project for a new automation (the open session's). */
  defaultProjectId?: string;
  navigate: (route: AutomationRoute) => void;
  onOpenSession: (id: string) => void;
  onOpenMenu: () => void;
  onExpandSidebar?: () => void;
}) {
  const { state } = model;
  const [deleting, setDeleting] = useState<Automation | null>(null);
  const timezone = useMemo(() => browserTimeZone(), []);
  const find = (id: string) => state.automations.find((a) => a.id === id) ?? null;

  const actions: AutomationActions = {
    run: (a) => void model.runNow(a),
    edit: (a) => navigate({ kind: 'edit', id: a.id }),
    duplicate: (a) => navigate({ kind: 'new', from: a.id }),
    remove: (a) => setDeleting(a),
  };

  const back = (
    <IconButton label="Back to automations" onClick={() => navigate({ kind: 'list' })}>
      <ArrowLeft className="h-5 w-5" />
    </IconButton>
  );
  const header = (title: string, options: { subtitle?: string; leading?: boolean; actions?: React.ReactNode; width?: 'page' | 'form' } = {}) => (
    <PaneHeader
      title={title}
      subtitle={options.subtitle}
      leading={options.leading ? back : undefined}
      actions={options.actions}
      width={options.width}
      onOpenMenu={onOpenMenu}
      onExpandSidebar={onExpandSidebar}
    />
  );

  let content: React.ReactNode;
  if (route.kind === 'list' || state.status === 'unsupported' || state.status === 'loading' || state.status === 'error') {
    const showNew = route.kind === 'list' && state.status === 'ready' && state.automations.length > 0;
    content = (
      <>
        {header('Automations', {
          leading: route.kind !== 'list',
          actions: showNew && (
            <Button
              variant="primary"
              aria-label="New automation"
              title="New automation"
              className="min-h-[36px] w-9 shrink-0 px-0 can-hover:min-h-[32px] sm:w-auto sm:px-3"
              onClick={() => navigate({ kind: 'new' })}
            >
              <Plus className="h-4 w-4" aria-hidden /> <span className="hidden whitespace-nowrap sm:inline">New automation</span>
            </Button>
          ),
        })}
        <div className="scroll-thin flex min-h-0 flex-1 flex-col overflow-y-auto">
          <AutomationList
            state={state}
            actions={actions}
            onOpen={(a) => navigate({ kind: 'detail', id: a.id })}
            onNew={() => navigate({ kind: 'new' })}
            onToggle={(a, enabled) => void model.setEnabled(a, enabled)}
            onOpenSession={onOpenSession}
            onRetry={model.refresh}
          />
        </div>
      </>
    );
  } else if (route.kind === 'detail') {
    const automation = find(route.id);
    content = automation ? (
      <>
        {header(automation.name, {
          leading: true,
          subtitle: automation.schedule_description,
          actions: <AutomationMenuButton automation={automation} actions={actions} />,
        })}
        <div className="scroll-thin min-h-0 flex-1 overflow-y-auto">
          <AutomationDetail
            api={api}
            socket={socket}
            automation={automation}
            onEdit={() => navigate({ kind: 'edit', id: automation.id })}
            onRun={() => model.runNow(automation)}
            onToggle={(enabled) => void model.setEnabled(automation, enabled)}
            onOpenSession={onOpenSession}
          />
        </div>
      </>
    ) : (
      <Missing header={header('Automation', { leading: true })} onBack={() => navigate({ kind: 'list' })} />
    );
  } else {
    const source = route.kind === 'edit' ? find(route.id) : route.from ? find(route.from) : null;
    const editing = route.kind === 'edit';
    if ((editing || (route.kind === 'new' && route.from)) && !source) {
      content = <Missing header={header('Automation', { leading: true })} onBack={() => navigate({ kind: 'list' })} />;
    } else {
      const initial = editing
        ? formFromAutomation(source!, timezone)
        : source
          ? duplicateForm(source, timezone)
          : emptyForm(timezone, defaultProjectId && projects.some((p) => p.id === defaultProjectId) ? defaultProjectId : projects.length === 1 ? projects[0]!.id : '');
      const leave = () => navigate(editing ? { kind: 'detail', id: source!.id } : { kind: 'list' });
      content = (
        <>
          {header(editing ? `Edit ${source!.name}` : 'New automation', { leading: true, width: 'form' })}
          <AutomationEditor
            key={`${route.kind}:${editing ? route.id : route.from ?? ''}`}
            api={api}
            initial={initial}
            editing={editing}
            projects={projects}
            models={models}
            onCancel={leave}
            onSave={async (input) => {
              const saved = await model.save(input, editing ? source!.id : undefined);
              navigate({ kind: 'detail', id: saved.id });
              return saved;
            }}
          />
        </>
      );
    }
  }

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      {content}
      {deleting && (
        <DeleteAutomationDialog
          automation={deleting}
          onCancel={() => setDeleting(null)}
          onConfirm={() => {
            const target = deleting;
            setDeleting(null);
            void model.remove(target).then((ok) => {
              if (ok && route.kind !== 'list') navigate({ kind: 'list' });
            });
          }}
        />
      )}
    </div>
  );
}

function Missing({ header, onBack }: { header: React.ReactNode; onBack: () => void }) {
  return (
    <>
      {header}
      <div className="flex flex-1 flex-col items-center justify-center gap-3 px-6 text-center">
        <p className="text-[15px] font-medium">This automation no longer exists</p>
        <Button onClick={onBack}>Back to automations</Button>
      </div>
    </>
  );
}
