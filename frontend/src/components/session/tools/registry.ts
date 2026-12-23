// Tool name → card renderer selection and per-tool header summaries.

import { summarizeToolArgs } from '../../../lib/format';
import { SUBAGENT_TOOLS, type ToolCard } from '../../../session/state';
import { isCreateSessionTool } from './attachedSession';
import { canonicalTool } from './canonical';
import { argPath, parseArgs, toolDiffFor, type ToolDiff } from './fileChanges';

export type ToolRenderer = { kind: 'diff'; diff: ToolDiff } | { kind: 'shell'; command: string } | { kind: 'generic' };

const SHELL_TOOLS = new Set(['shell', 'bash']);

/** Picks the body renderer for a tool call; anything unrecognized uses the generic JSON view. */
export function selectRenderer(rawName: string, rawArgs: unknown): ToolRenderer {
  if (SUBAGENT_TOOLS.has(rawName) || isCreateSessionTool(rawName)) return { kind: 'generic' };
  const { name, args } = canonicalTool(rawName, rawArgs);
  const diff = toolDiffFor(name, args);
  if (diff) return { kind: 'diff', diff };
  if (SHELL_TOOLS.has(name)) {
    const command = parseArgs(args)?.command;
    if (typeof command === 'string') return { kind: 'shell', command };
  }
  return { kind: 'generic' };
}

function num(value: unknown): number | null {
  return typeof value === 'number' && Number.isFinite(value) ? value : null;
}

/** One-line header summary; read/grep/glob get richer labels than the generic key scan. */
export function toolSummary(rawName: string, rawArgs: unknown): string {
  const { name, args } = canonicalTool(rawName, rawArgs);
  const record = parseArgs(args);
  if (record) {
    if (name === 'read') {
      const path = argPath(record);
      const offset = num(record.offset);
      const limit = num(record.limit);
      if (path && (offset !== null || limit !== null)) {
        const start = offset ?? 1;
        return limit !== null ? `${path} · L${start}–${start + limit - 1}` : `${path} · from L${start}`;
      }
    }
    if (name === 'grep' || name === 'glob') {
      const pattern = typeof record.pattern === 'string' ? record.pattern : '';
      const where = typeof record.path === 'string' && record.path ? ` in ${record.path}` : '';
      const include = typeof record.include === 'string' && record.include ? ` (${record.include})` : '';
      if (pattern) return `${pattern}${where}${include}`;
    }
    if (name === 'call_mcp_tool') {
      const server =
        typeof record.ServerName === 'string'
          ? record.ServerName
          : typeof record.server === 'string'
            ? record.server
            : '';
      const tool =
        typeof record.ToolName === 'string'
          ? record.ToolName
          : typeof record.tool === 'string'
            ? record.tool
            : '';
      const target = [server, tool].filter(Boolean).join('/');
      if (target) {
        const inner = record.Arguments ?? record.arguments;
        const innerSummary = inner && typeof inner === 'object' && Object.keys(inner).length > 0 ? summarizeToolArgs(inner, 64) : '';
        return innerSummary ? `${target} · ${innerSummary}` : target;
      }
    }
  }
  return summarizeToolArgs(args);
}

/** How a call renders in the transcript: diff card, subagent row, session row, or a quiet one-line row. */
export type ToolKind = 'diff' | 'subagent' | 'session' | 'quiet';

export function toolKind(renderer: ToolRenderer, name: string, steered?: ToolCard['steered']): ToolKind {
  // A call the user's steer ended gets no diff or worker card: it did not finish.
  if (steered) return 'quiet';
  if (SUBAGENT_TOOLS.has(name)) return 'subagent';
  if (isCreateSessionTool(name)) return 'session';
  return renderer.kind === 'diff' ? 'diff' : 'quiet';
}
