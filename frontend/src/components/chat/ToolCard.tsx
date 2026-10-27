// ---------------------------------------------------------------------------
// ToolCard — inline tool invocation card rendered in the main chat transcript.
//
// Tool types:
//   shell      → "$ <command>" + terminal output card, collapsible earlier
//                lines, exit status indicator
//   read/write → path chip + line-numbered code preview
//   edit/patch → red/green diff view (removed / added lines)
//   general    → brief arguments + collapsible result card (todo, question,
//                subagent, grep, glob, …)
//
// Status: running (subtle pulse) | completed (green check) | failed (red cross)
// ---------------------------------------------------------------------------

import { useCallback, useState } from "react"
import {
  Activity,
  AlertCircle,
  Check,
  CheckCircle,
  Code,
  Copy,
  FileText,
  Terminal,
} from "lucide-react"
import { cn } from "@/components/ui"
import type { ToolCall, ToolResult } from "@/types"

interface ToolCardProps {
  call: ToolCall
  result: ToolResult | null
  status: "running" | "completed" | "failed"
  durationMs: number | null
}

interface ToolArgs {
  command?: string
  path?: string
  line_offset?: number
  line_count?: number
  old_string?: string
  new_string?: string
  text?: string
  question?: string
  agent?: string
  prompt?: string
}

const MAX_VISIBLE_LINES = 10

function safeArgs(arguments_: unknown): ToolArgs {
  if (arguments_ && typeof arguments_ === "object" && !Array.isArray(arguments_)) {
    return arguments_ as ToolArgs
  }
  return {}
}

function toolIcon(name: string): JSX.Element {
  const lower = name.toLowerCase()
  if (lower === "shell" || lower === "subagent") {
    return <Terminal size={14} className="text-terminal-muted" />
  }
  if (lower === "read" || lower === "write") {
    return <FileText size={14} className="text-terminal-muted" />
  }
  if (lower === "edit" || lower === "patch" || lower === "grep" || lower === "glob") {
    return <Code size={14} className="text-terminal-muted" />
  }
  return <Activity size={14} className="text-terminal-muted" />
}

function CopyButton({ text }: { text: string }): JSX.Element {
  const [copied, setCopied] = useState(false)

  const handleCopy = useCallback(async (): Promise<void> => {
    await navigator.clipboard.writeText(text)
    setCopied(true)
    setTimeout(() => setCopied(false), 1500)
  }, [text])

  return (
    <button
      type="button"
      onClick={handleCopy}
      className="flex items-center gap-1 rounded border border-terminal-border/40 bg-terminal-bg px-2 py-0.5 text-[10px] font-mono text-terminal-muted hover:bg-terminal-surface/50 hover:text-terminal-text transition-colors"
      aria-label="Copy to clipboard"
    >
      {copied ? (
        <Check size={12} className="text-green-400" />
      ) : (
        <Copy size={12} />
      )}
      {copied ? "copied" : "copy"}
    </button>
  )
}

function terminalLines(text: string): JSX.Element {
  return (
    <pre
      className="font-mono text-xs leading-relaxed text-terminal-text bg-terminal-bg/40 p-2.5 rounded border border-terminal-border/30 whitespace-pre-wrap break-words"
    >
      {text}
    </pre>
  )
}

function shellBody({
  call,
  result,
  status,
}: {
  call: ToolCall
  result: ToolResult | null
  status: ToolCardProps["status"]
}): JSX.Element {
  const { command } = safeArgs(call.arguments)
  const output = result?.output ?? ""
  const lines = output.split("\n")
  const [expanded, setExpanded] = useState(false)

  return (
    <div className="flex w-full flex-col gap-2 pt-0.5">
      <div className="flex items-center gap-1 text-[10px] font-mono text-terminal-muted">
        <span className="text-terminal-accent">$</span>{" "}
        {command !== undefined ? command : "(no command)"}
      </div>
      {status !== "running" && result !== null && (
        <div className="flex items-center gap-1 text-[10px] font-mono text-terminal-muted">
          exit {result.is_error ? "1 (error)" : "0"}
        </div>
      )}
      <div className="overflow-hidden">
        {lines.length > MAX_VISIBLE_LINES && !expanded ? (
          <>
            {terminalLines(lines.slice(lines.length - MAX_VISIBLE_LINES).join("\n"))}
            <button
              type="button"
              onClick={(): void => setExpanded(true)}
              className="mt-1 text-[10px] font-mono text-terminal-accent underline-offset-2 hover:underline"
            >
              {lines.length - MAX_VISIBLE_LINES} earlier lines ▾
            </button>
          </>
        ) : (
          <>
            {terminalLines(output)}
            {lines.length > MAX_VISIBLE_LINES && expanded && (
              <button
                type="button"
                onClick={(): void => setExpanded(false)}
                className="mt-1 text-[10px] font-mono text-terminal-accent underline-offset-2 hover:underline"
              >
                ▲ collapse
              </button>
            )}
          </>
        )}
      </div>
      {result !== null && output.length > 0 && (
        <div className="flex justify-end mt-1.5">
          <CopyButton text={output} />
        </div>
      )}
    </div>
  )
}

function codePreview({ output }: { output: string }): JSX.Element {
  const lines = output.split("\n")
  const visible = lines.slice(0, 40)

  return (
    <div className="flex flex-col gap-1">
      <div className="relative overflow-hidden">
        <div className="flex">
          <div className="pr-2 text-[10px] text-terminal-muted select-none border-r border-terminal-border/30">
            {visible.map((_, index) => index + 1)}
          </div>
          <div className="font-mono text-xs leading-relaxed text-terminal-text whitespace-pre-wrap break-words">
            {visible.join("\n")}
          </div>
        </div>
        {lines.length > 40 && (
          <div className="absolute bottom-0 left-0 w-full bg-terminal-bg/80 p-1 text-[10px] text-terminal-muted">
            … ({lines.length - 40} more lines)
          </div>
        )}
      </div>
      <div className="flex justify-end">
        <CopyButton text={output} />
      </div>
    </div>
  )
}

function readWriteBody({
  call,
  result,
}: {
  call: ToolCall
  result: ToolResult | null
}): JSX.Element {
  const { path } = safeArgs(call.arguments)
  const output = result?.output ?? ""

  return (
    <div className="flex w-full flex-col gap-2">
      <div className="flex items-center gap-2">
        <FileText size={12} className="text-terminal-muted" />
        <span className="text-[10px] font-mono text-terminal-muted uppercase tracking-tighter">
          path
        </span>
        <span
          className="flex-1 truncate text-xs font-mono text-terminal-text"
          title={path ?? "(no path)"}
        >
          {path ?? "(no path)"}
        </span>
        <span className="text-[10px] font-mono text-terminal-muted">
          {result !== null ? "read" : "pending…"}
        </span>
      </div>
      {result !== null && output.length > 0 ? (
        codePreview({ output })
      ) : (
        <p className="text-[11px] leading-relaxed font-mono text-terminal-muted">
          awaiting output…
        </p>
      )}
    </div>
  )
}

function diffBody({
  call,
}: {
  call: ToolCall
}): JSX.Element {
  const args = safeArgs(call.arguments)
  const oldLines = (args.old_string ?? "").split("\n")
  const newLines = (args.new_string ?? "").split("\n")

  if (args.old_string === args.new_string) {
    return (
      <p className="text-[11px] leading-relaxed font-mono text-terminal-muted">
        no changes
      </p>
    )
  }

  return (
    <div className="flex w-full gap-1">
      <div className="flex-1 flex-col border-r border-terminal-border/40">
        <div className="px-2 py-1 text-[10px] font-mono text-red-400 uppercase tracking-tighter">
          − removed
        </div>
        <pre className="p-2 font-mono text-xs leading-relaxed text-red-400/80 whitespace-pre-wrap break-words">
          {oldLines.join("\n")}
        </pre>
      </div>
      <div className="flex-1 flex-col border-l border-terminal-border/40">
        <div className="px-2 py-1 text-[10px] font-mono text-green-400 uppercase tracking-tighter">
          + added
        </div>
        <pre className="p-2 font-mono text-xs leading-relaxed text-green-400/80 whitespace-pre-wrap break-words">
          {newLines.join("\n")}
        </pre>
      </div>
    </div>
  )
}

function briefArgument(key: string, value: unknown): JSX.Element {
  const text = typeof value === "string" ? value : String(value)
  return (
    <div className="flex items-start gap-1 text-[10px] font-mono text-terminal-muted">
      <span className="shrink-0">{key}:</span>{" "}
      <span className="text-terminal-text break-words">{text}</span>
    </div>
  )
}

function argsBody({ call }: { call: ToolCall }): JSX.Element {
  const args = safeArgs(call.arguments)
  const entries: Array<{ key: string; value: unknown }> = []

  if (args.text !== undefined) entries.push({ key: "todo", value: args.text })
  if (args.question !== undefined) {
    entries.push({ key: "question", value: args.question })
  }
  if (args.agent !== undefined) entries.push({ key: "agent", value: args.agent })
  if (args.prompt !== undefined) {
    entries.push({ key: "prompt", value: args.prompt })
  }
  if (args.path !== undefined) entries.push({ key: "path", value: args.path })
  if (args.command !== undefined) {
    entries.push({ key: "command", value: args.command })
  }

  if (entries.length > 0) {
    return (
      <div className="flex w-full flex-col gap-1">
        {entries.map((entry) => briefArgument(entry.key, entry.value))}
      </div>
    )
  }

  return (
    <div className="flex w-full flex-col gap-1">
      <div className="text-[10px] font-mono text-terminal-muted uppercase">
        arguments
      </div>
      <pre className="font-mono text-xs text-terminal-text whitespace-pre-wrap break-words">
        {JSON.stringify(call.arguments, null, 2)}
      </pre>
    </div>
  )
}

function generalBody({
  call,
  result,
  status,
}: {
  call: ToolCall
  result: ToolResult | null
  status: ToolCardProps["status"]
}): JSX.Element {
  return (
    <div className="flex w-full flex-col gap-2 pt-0.5">
      <div className="flex items-center gap-2 text-[10px] font-mono text-terminal-muted uppercase tracking-tighter">
        arguments
      </div>
      {argsBody({ call })}
      {result !== null ? (
        <div className="flex flex-col gap-1">
          <div className="text-[10px] font-mono text-terminal-muted uppercase tracking-tighter">
            result
          </div>
          <div
            className="rounded border border-terminal-border/40 bg-terminal-bg p-2"
          >
            <pre className="font-mono text-xs text-terminal-text whitespace-pre-wrap break-words">
              {result.output}
            </pre>
          </div>
          <div className="flex justify-end">
            <CopyButton text={result.output} />
          </div>
        </div>
      ) : status === "running" ? (
        <p className="text-[11px] leading-relaxed font-mono text-terminal-muted">
          executing…
        </p>
      ) : null}
    </div>
  )
}

export function ToolCard({
  call,
  result,
  status,
  durationMs,
}: ToolCardProps): JSX.Element {
  const lower = call.name.toLowerCase()
  const isShell = lower === "shell"
  const isReadWrite = lower === "read" || lower === "write"
  const isDiff = lower === "edit" || lower === "patch"

  const body =
    isShell ? (
      shellBody({ call, result, status })
    ) : isReadWrite ? (
      readWriteBody({ call, result })
    ) : isDiff ? (
      diffBody({ call })
    ) : (
      generalBody({ call, result, status })
    )

  return (
    <section
      className={cn(
        "flex w-full flex-col overflow-hidden border border-terminal-border rounded-lg",
        status === "running"
          ? "bg-terminal-surface/30 border-terminal-accent/40"
          : status === "failed"
            ? "bg-red-400/5 border-red-400/20"
            : "bg-terminal-bg/20",
      )}
    >
      <div className="flex items-center justify-between gap-2 px-3 py-2 border-b border-terminal-border/40 bg-terminal-surface/40">
        <div className="flex items-center gap-2">
          {toolIcon(call.name)}
          <span className="text-[10px] font-mono text-terminal-text uppercase tracking-tighter">
            {call.name}
          </span>
        </div>
        {status === "running" ? (
          <span className="flex items-center gap-1.5 text-[10px] font-mono text-terminal-accent animate-pulse">
            <Activity className="w-3 h-3" /> running{durationMs !== null ? ` · ${durationMs}ms` : ""}
          </span>
        ) : status === "completed" ? (
          <span className="flex items-center gap-1.5 text-[10px] font-mono text-green-400">
            <CheckCircle className="w-3 h-3" /> completed{durationMs !== null ? ` · ${durationMs}ms` : ""}
          </span>
        ) : (
          <span className="flex items-center gap-1.5 text-[10px] font-mono text-red-400">
            <AlertCircle className="w-3 h-3" /> failed{durationMs !== null ? ` · ${durationMs}ms` : ""}
          </span>
        )}
      </div>
      <div className="p-3">{body}</div>
    </section>
  )
}
