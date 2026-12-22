// Maps external-engine tool calls (Claude Code, Antigravity) onto mahcode's
// native tool vocabulary so they get the same cards and labels: diff cards for
// edits/writes, shell rows for commands, `Read path · L1–40` rows, etc.
//
// Only presentation is affected: the expanded generic view still shows the raw
// arguments. Unknown names pass through unchanged, and canonical input maps to
// itself, so applying this more than once is harmless.

import { parseArgs } from './fileChanges';

type Args = Record<string, unknown>;

interface Alias {
  name: string;
  /** Rewrites engine-specific argument keys into mahcode's shape. */
  args?: (record: Args) => Args;
  /** Overrides both tool name and arguments when the shape depends on args. */
  resolve?: (record: Args) => CanonicalTool;
}

function pick(record: Args, ...keys: string[]): unknown {
  for (const key of keys) if (record[key] !== undefined) return record[key];
  return undefined;
}

function num(value: unknown): number | undefined {
  if (typeof value === 'number' && Number.isFinite(value)) return value;
  if (typeof value === 'string' && value.trim() && Number.isFinite(Number(value))) return Number(value);
  return undefined;
}

/** `StartLine`/`EndLine` (1-based, inclusive) → `offset`/`limit`. */
function lineRange(record: Args): Args {
  const start = num(record.StartLine);
  const end = num(record.EndLine);
  const out: Args = {};
  if (start !== undefined) out.offset = start;
  if (end !== undefined) out.limit = end - (start ?? 1) + 1;
  return out;
}

/** Antigravity `multi_replace_file_content` / `edit_file` chunks → mahcode `edits[]`. */
function chunks(value: unknown): Args[] | undefined {
  let list = value;
  if (typeof list === 'string') {
    try {
      list = JSON.parse(list);
    } catch {
      return undefined;
    }
  }
  if (!Array.isArray(list)) return undefined;
  return list.flatMap((chunk) => {
    const c = parseArgs(chunk);
    return c
      ? [{ old_string: pick(c, 'TargetContent', 'Target') ?? '', new_string: pick(c, 'ReplacementContent', 'Replacement') ?? '' }]
      : [];
  });
}

const ALIASES: Record<string, Alias> = {
  // --- Claude Code (PascalCase names; argument keys already match) -------
  Edit: { name: 'edit' },
  MultiEdit: { name: 'multiedit' },
  Write: { name: 'write' },
  NotebookEdit: {
    name: 'edit',
    args: (r) => ({ path: r.notebook_path, old_string: '', new_string: r.new_source ?? '' }),
  },
  Bash: { name: 'shell' },
  Read: { name: 'read' },
  Grep: { name: 'grep', args: (r) => ({ ...r, include: r.glob ?? r.type }) },
  Glob: { name: 'glob' },
  LS: { name: 'list' },
  WebFetch: { name: 'web_fetch' },
  WebSearch: { name: 'web_search' },
  TodoWrite: { name: 'todowrite' },
  Skill: { name: 'skill', args: (r) => ({ ...r, name: r.skill ?? r.name }) },

  // --- Antigravity (snake_case names, PascalCase argument keys) ----------
  edit_file: {
    name: 'edit',
    resolve: (r) => {
      const edits = chunks(r.Edits);
      if (edits) return { name: 'multiedit', args: { path: r.Path, edits } };
      return { name: 'edit', args: { path: r.Path, old_string: r.Target ?? '', new_string: r.Replacement ?? '' } };
    },
  },
  replace_file_content: {
    name: 'edit',
    args: (r) => ({
      path: r.TargetFile,
      old_string: r.TargetContent ?? '',
      new_string: r.ReplacementContent ?? '',
      replace_all: r.AllowMultiple === true,
    }),
  },
  multi_replace_file_content: {
    name: 'multiedit',
    args: (r) => ({ path: r.TargetFile, edits: chunks(r.ReplacementChunks) ?? [] }),
  },
  write_to_file: { name: 'write', args: (r) => ({ path: r.TargetFile, content: r.CodeContent ?? '' }) },
  write_file: { name: 'write', args: (r) => ({ path: r.Path, content: r.Content ?? '' }) },
  run_command: { name: 'shell', args: (r) => ({ command: r.CommandLine, cwd: r.Cwd }) },
  view_file: { name: 'read', args: (r) => ({ path: r.AbsolutePath, ...lineRange(r) }) },
  read_file: { name: 'read', args: (r) => ({ path: r.Path, ...lineRange(r) }) },
  grep_search: { name: 'grep', args: (r) => ({ pattern: r.Query, path: r.SearchPath, include: r.Includes }) },
  find_by_name: { name: 'glob', args: (r) => ({ pattern: r.Pattern, path: r.SearchDirectory }) },
  list_dir: { name: 'list', args: (r) => ({ path: r.DirectoryPath }) },
  search_web: { name: 'web_search', args: (r) => ({ query: r.query ?? r.Query }) },
  read_url_content: { name: 'web_fetch', args: (r) => ({ url: r.Url ?? r.url }) },
};

export interface CanonicalTool {
  name: string;
  args: unknown;
}

/** Engine tool call → mahcode tool name + argument shape (identity for native tools). */
export function canonicalTool(name: string, args: unknown): CanonicalTool {
  const alias = ALIASES[name];
  if (!alias) return { name, args };
  if (alias.resolve) {
    const record = parseArgs(args);
    return record ? alias.resolve(record) : { name: alias.name, args };
  }
  if (!alias.args) return { name: alias.name, args };
  const record = parseArgs(args);
  return { name: alias.name, args: record ? alias.args(record) : args };
}
