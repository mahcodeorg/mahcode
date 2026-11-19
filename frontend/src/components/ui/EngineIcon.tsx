import { AntigravityIcon } from './AntigravityIcon';
import { ClaudeCodeIcon } from './ClaudeCodeIcon';
import { CodexIcon } from './CodexIcon';

export type ExternalEngine = 'antigravity' | 'claude-code' | 'codex';

/** External CLI engine named by any of `hints` (agent, model id, provider, title). */
export function externalEngine(...hints: (string | null | undefined)[]): ExternalEngine | null {
  const text = hints.filter(Boolean).join(' ').toLowerCase();
  if (text.includes('antigravity')) return 'antigravity';
  if (text.includes('claude-code') || text.includes('claude-cli')) return 'claude-code';
  if (/(^|[\s/])codex(-cli)?([\s/]|$)/.test(text)) return 'codex';
  return null;
}

/** Brand icon for an external engine, or nothing for native models. */
export function EngineIcon({ engine, className }: { engine: ExternalEngine | null; className?: string }) {
  if (engine === 'antigravity') return <AntigravityIcon className={className} />;
  if (engine === 'claude-code') return <ClaudeCodeIcon className={className} />;
  if (engine === 'codex') return <CodexIcon className={className} />;
  return null;
}
