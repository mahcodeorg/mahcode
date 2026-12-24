import { useState } from 'react';
import { CodeFrame } from '../CodeFrame';
import { MCP_SECTION } from '../../content/siteContent';

const MCP_CALL_TRACE = [
  {
    tool: 'list_bots',
    args: '{ project_id: "acme-api" }',
    result: 'bots list · Repo Maintainer (active), Release Scout (thinking), Docs Keeper (idle), Spec Critic (needs OK)',
    tone: 'ok',
  },
  {
    tool: 'bot_get',
    args: '{ bot_id: "repo-maintainer" }',
    result: 'context: 42k / 300k · last_compaction: "lossless-split-tail · kept 3 turns"',
    tone: 'accent',
  },
  {
    tool: 'create_automation',
    args: '{ name: "PR triage", schedule: "0 9 * * 1-5", target_bot_id: "repo-maintainer" }',
    result: 'automation: "pr-triage" · next_run_at: "Mon 09:00"',
    tone: 'violet',
  },
  {
    tool: 'wait_for_session',
    args: '{ session_id: "9f4c2a1b", timeout_seconds: 600 }',
    result: 'status: "idle" · 0 polls · latest_result: "28 tests pass"',
    tone: 'ok',
  },
  {
    tool: 'get_session_logs',
    args: '{ session_id: "9f4c2a1b", query: "retry" }',
    result: '3 matching steps returned with around_index context',
    tone: 'muted',
  },
] as const;

export function McpControlMock() {
  const [activeMcpTab, setActiveMcpTab] = useState(MCP_SECTION.snippets[0]!.id);
  const selectedMcpSnippet =
    MCP_SECTION.snippets.find((s) => s.id === activeMcpTab) ?? MCP_SECTION.snippets[0]!;

  return (
    <div className="mock-mcp-stack">
      <div className="mock-shell mock-mcp-trace" aria-label="External MCP bot lifecycle trace">
        <div className="mock-mcp-trace__head">
          <span>External MCP · Bots &amp; Sessions</span>
          <span className="mock-chip mock-chip--accent">mahcode mcp serve</span>
        </div>

        <div className="mock-mcp-trace__rows">
          {MCP_CALL_TRACE.map((step, idx) => (
            <div key={step.tool} className="mock-mcp-step">
              <div className="mock-mcp-step__top">
                <span className="mock-mcp-step__num">0{idx + 1}</span>
                <code className="mock-mcp-step__tool">{step.tool}</code>
                <span className="mock-mcp-step__args">{step.args}</span>
              </div>
              <div
                className={
                  step.tone === 'ok'
                    ? 'mock-mcp-step__res mock-mcp-step__res--ok'
                    : step.tone === 'accent'
                      ? 'mock-mcp-step__res mock-mcp-step__res--accent'
                      : step.tone === 'violet'
                        ? 'mock-mcp-step__res mock-mcp-step__res--accent'
                        : 'mock-mcp-step__res'
                }
              >
                → {step.result}
              </div>
            </div>
          ))}
        </div>
      </div>

      <div>
        <div className="mcp-tabs" style={{ marginTop: 0 }} role="tablist" aria-label="MCP transport examples">
          {MCP_SECTION.snippets.map((snippet) => (
            <button
              key={snippet.id}
              type="button"
              role="tab"
              aria-selected={activeMcpTab === snippet.id}
              className={activeMcpTab === snippet.id ? 'mcp-tab mcp-tab--active' : 'mcp-tab'}
              onClick={() => setActiveMcpTab(snippet.id)}
            >
              {snippet.id}
            </button>
          ))}
        </div>

        <CodeFrame
          label={selectedMcpSnippet.label}
          status={selectedMcpSnippet.status}
          code={selectedMcpSnippet.code}
        />
      </div>
    </div>
  );
}
