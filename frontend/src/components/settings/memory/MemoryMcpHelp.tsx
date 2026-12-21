// Collapsible "how agents use memory" note with MCP call examples (Settings → Memory).

const SEARCH_EXAMPLE = `{
  "name": "memory_search",
  "arguments": { "query": "commit style tests", "directory": "/path/to/project", "limit": 8 }
}`;

const REMEMBER_EXAMPLE = `{
  "name": "memory_remember",
  "arguments": {
    "content": "Prefers small commits pushed straight to main",
    "kind": "workflow",
    "scope": "project",
    "directory": "/path/to/project"
  }
}`;

export function MemoryMcpHelp({ enabled }: { enabled: boolean }) {
  return (
    <details className="group rounded-xl border border-border bg-bg/40 text-xs text-muted">
      <summary className="cursor-pointer select-none px-3.5 py-2.5 font-medium text-fg">
        How agents use memory {enabled ? '' : '(currently off)'}
      </summary>
      <div className="space-y-2.5 px-3.5 pb-3.5">
        <p>
          Native models get a built-in <code className="font-mono">memory</code> tool. Claude Code, Antigravity and other
          external engines use the <code className="font-mono">memory_search</code> and{' '}
          <code className="font-mono">memory_remember</code> tools of the daemon&apos;s MCP server (
          <code className="font-mono">local-mahcode</code>), and are told to search memory before non-trivial tasks.
          Memories are never added to prompts automatically.
        </p>
        <p>
          Project scope is resolved from <code className="font-mono">session_id</code>, else from{' '}
          <code className="font-mono">directory</code> (longest matching project path); otherwise only global memories
          are used.
        </p>
        <div className="text-[11px] font-medium text-faint">Search</div>
        <pre className="overflow-x-auto rounded-lg bg-bg p-2.5 font-mono text-[11px] text-fg">{SEARCH_EXAMPLE}</pre>
        <div className="text-[11px] font-medium text-faint">Remember</div>
        <pre className="overflow-x-auto rounded-lg bg-bg p-2.5 font-mono text-[11px] text-fg">{REMEMBER_EXAMPLE}</pre>
        <p>
          Kinds: user_preference, coding_style, project_fact, workflow, tooling, correction, other. Content max 500
          characters; search returns up to 25 results.
        </p>
      </div>
    </details>
  );
}
