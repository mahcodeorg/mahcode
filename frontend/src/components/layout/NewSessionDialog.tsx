import { clsx } from 'clsx';
import { FolderGit2, FolderPlus } from 'lucide-react';
import { useState, type ReactNode } from 'react';
import type { ApiClient } from '../../api/http';
import type { ProjectRecord } from '../../api/types';
import { baseName, exampleFolder, isAbsoluteServerPath, serverOs, unquotePath } from '../../lib/paths';
import { useServerOs } from '../../lib/useServerOs';
import { Button, Field, inputClass, Spinner } from '../ui/primitives';
import { Sheet } from '../ui/Sheet';

const NEW_PROJECT = '__new__';

export function NewSessionDialog({
  api,
  projects,
  defaultProjectId,
  registerProject = false,
  onClose,
  onPicked,
  onProjectCreated,
}: {
  api: ApiClient;
  projects: ProjectRecord[];
  defaultProjectId?: string;
  /** Start in the "register a project by path" mode. */
  registerProject?: boolean;
  onClose: () => void;
  /** The project to start the (unsent) session in; the session is created on its first message. */
  onPicked: (projectId: string) => void;
  onProjectCreated: () => void;
}) {
  const [projectId, setProjectId] = useState<string>(registerProject ? NEW_PROJECT : defaultProjectId ?? projects[projects.length - 1]?.id ?? NEW_PROJECT);
  const [path, setPath] = useState('');
  const [name, setName] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const os = useServerOs(api, projectId === NEW_PROJECT);

  const create = async () => {
    setBusy(true);
    setError(null);
    try {
      let target = projectId;
      if (projectId === NEW_PROJECT) {
        const folder = unquotePath(path);
        const system = os ?? (await serverOs(api));
        if (!isAbsoluteServerPath(folder, system)) throw new Error('Enter an absolute directory path on the server.');
        const projectName = name.trim() || baseName(folder);
        const project = await api.createProject({ path: folder, name: projectName });
        onProjectCreated();
        target = project.id;
      }
      onPicked(target);
    } catch (e) {
      setError((e as Error).message);
      setBusy(false);
    }
  };

  return (
    <Sheet
      title={registerProject ? 'New project' : 'New session'}
      onClose={onClose}
      footer={
        <div className="flex justify-end gap-2">
          <Button variant="ghost" onClick={onClose}>
            Cancel
          </Button>
          <Button variant="primary" onClick={() => void create()} disabled={busy}>
            {busy && <Spinner />} {registerProject ? 'Create' : 'Continue'}
          </Button>
        </div>
      }
    >
      <p className="mb-3 text-sm text-muted">Project</p>
      <ul className="space-y-1.5">
        {[...projects].reverse().map((project) => (
          <li key={project.id}>
            <ProjectOption
              selected={projectId === project.id}
              onSelect={() => setProjectId(project.id)}
              title={project.name}
              subtitle={project.path}
              icon={<FolderGit2 className="h-4 w-4" />}
            />
          </li>
        ))}
        <li>
          <ProjectOption
            selected={projectId === NEW_PROJECT}
            onSelect={() => setProjectId(NEW_PROJECT)}
            title="Register a project"
            subtitle="Add a directory on the server"
            icon={<FolderPlus className="h-4 w-4" />}
          />
        </li>
      </ul>
      {projectId === NEW_PROJECT && (
        <div className="mt-4 space-y-3">
          <Field label="Directory on server">
            <input className={inputClass} value={path} onChange={(e) => setPath(e.target.value)} placeholder={exampleFolder(os, 'code', 'app')} autoCapitalize="off" autoCorrect="off" spellCheck={false} />
          </Field>
          <Field label="Name" hint="Defaults to the directory name">
            <input className={inputClass} value={name} onChange={(e) => setName(e.target.value)} />
          </Field>
        </div>
      )}
      {error && <p className="mt-3 text-sm text-danger">{error}</p>}
    </Sheet>
  );
}

function ProjectOption({
  selected,
  onSelect,
  title,
  subtitle,
  icon,
}: {
  selected: boolean;
  onSelect: () => void;
  title: string;
  subtitle: string;
  icon: ReactNode;
}) {
  return (
    <button
      type="button"
      onClick={onSelect}
      aria-pressed={selected}
      className={clsx(
        'flex min-h-[52px] w-full items-center gap-3 rounded-lg border px-3 py-2 text-left transition-colors',
        selected ? 'border-accent bg-accent/5' : 'border-border hover:bg-raised',
      )}
    >
      <span className={clsx('shrink-0', selected ? 'text-accent' : 'text-muted')}>{icon}</span>
      <span className="min-w-0">
        <span className="block truncate text-sm font-medium">{title}</span>
        <span className="block truncate font-mono text-xs text-muted">{subtitle}</span>
      </span>
    </button>
  );
}
