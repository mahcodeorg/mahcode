import { useState } from 'react';
import { CodeFrame } from '../CodeFrame';
import { MCP_SECTION } from '../../content/siteContent';

const MCP_CALL_TRACE = [
  {
    tool: 'create_session',
    args: '{ directory: "~/work/api", ttl_seconds: 3600 }',
    result: 'session_id: "9f4c2a1b" · status: "idle"',
    tone: 'ok',
  },
  {
    tool: 'send_message',
    args: '{ prompt: "Fix retry check", stream: true }',
    result: 'notifications/session_stream · tool_start -> text_delta',
    tone: 'accent',
  },
  {
    tool: 'wait_for_session',
    args: '{ session_id: "9f4c2a1b", timeout_seconds: 600 }',
    result: 'status: "idle" · 0 polls · latest_result: "14 tests pass"',
    tone: 'ok',
  },
  {
    tool: 'get_session_logs',
    args: '{ session_id: "9f4c2a1b", query: "rate_limit" }',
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
      <div className="mock-shell mock-mcp-trace" aria-label="External MCP session lifecycle trace">
        <div className="mock-mcp-trace__head">
          <span>External MCP Lifecycle</span>
          <span className="mock-chip mock-chip--accent">mc mcp serve</span>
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
