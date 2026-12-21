import type { ModelInfo } from '../../api/types';
import { externalEngine, type ExternalEngine } from '../ui/EngineIcon';

/** One entry of the tab strip's "+" menu. */
export type NewTabOption =
  | { kind: 'terminal'; id: 'terminal'; label: string }
  | { kind: 'session'; id: string; label: string; engine: ExternalEngine | null; model: string | null };

const ENGINE_LABEL: Record<ExternalEngine, string> = {
  'claude-code': 'Claude Code',
  antigravity: 'Antigravity',
  codex: 'Codex',
};

const ENGINE_ORDER: ExternalEngine[] = ['claude-code', 'codex', 'antigravity'];

/** Model a new session of `engine` starts with: its `/default` model, else the active one, else the first. */
function engineModel(models: readonly ModelInfo[], engine: ExternalEngine): string | null {
  const own = models.filter((m) => externalEngine(m.provider, m.id) === engine);
  return (own.find((m) => m.id.endsWith('/default')) ?? own.find((m) => m.isActive) ?? own[0])?.id ?? null;
}

/**
 * "+" menu entries: a project terminal (when the pane has one), a session with
 * the usual default model, and one per external engine present in the catalog.
 */
export function newTabOptions(models: readonly ModelInfo[], terminal: boolean): NewTabOption[] {
  const options: NewTabOption[] = [];
  if (terminal) options.push({ kind: 'terminal', id: 'terminal', label: 'Terminal' });
  options.push({ kind: 'session', id: 'session', label: 'Agent session', engine: null, model: null });
  for (const engine of ENGINE_ORDER) {
    const model = engineModel(models, engine);
    if (model) options.push({ kind: 'session', id: `engine:${engine}`, label: ENGINE_LABEL[engine], engine, model });
  }
  return options;
}
