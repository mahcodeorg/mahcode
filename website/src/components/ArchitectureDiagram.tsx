import { ArrowDown, ArrowUp } from 'lucide-react';

export function ArchitectureDiagram() {
  return (
    <figure
      className="arch-diagram"
      aria-label="Workspace crate architecture: mahcode-cli drives mahcode-tui, Web/Mobile, and External API, which connect to mahcode-server, backed by mahcode-agent, mahcode-provider, mahcode-tools, and mahcode-core"
    >
      <div className="arch-node arch-node--top">
        <span className="arch-node__title">mahcode-cli</span>
        <span className="arch-node__sub">run · serve · server · web · tui · auth · mcp · relay</span>
      </div>

      <div className="arch-connector" aria-hidden="true">
        <ArrowDown size={16} />
      </div>

      <div className="arch-row-3">
        <div className="arch-node">
          <span className="arch-node__title">mahcode-tui</span>
          <span className="arch-node__sub">Ratatui client</span>
        </div>
        <div className="arch-node">
          <span className="arch-node__title">Web / Mobile</span>
          <span className="arch-node__sub">React · Mac · App</span>
        </div>
        <div className="arch-node">
          <span className="arch-node__title">External API</span>
          <span className="arch-node__sub">REST · WS · MCP</span>
        </div>
      </div>

      <div className="arch-connector" aria-hidden="true">
        <ArrowDown size={16} />
      </div>

      <div className="arch-node arch-node--hub">
        <span className="arch-node__title">mahcode-server</span>
        <span className="arch-node__sub">Axum REST/WS · SQLite · JSONL · MCP · Relay</span>
      </div>

      <div className="arch-connector" aria-hidden="true">
        <ArrowDown size={16} />
      </div>

      <div className="arch-row-3">
        <div className="arch-node">
          <span className="arch-node__title">mahcode-agent</span>
          <span className="arch-node__sub">Runner · subagents</span>
        </div>
        <div className="arch-node">
          <span className="arch-node__title">mahcode-provider</span>
          <span className="arch-node__sub">LLM streaming</span>
        </div>
        <div className="arch-node">
          <span className="arch-node__title">mahcode-tools</span>
          <span className="arch-node__sub">Tool contracts</span>
        </div>
      </div>

      <div className="arch-connector" aria-hidden="true">
        <ArrowUp size={16} />
      </div>

      <div className="arch-node arch-node--core">
        <span className="arch-node__title">mahcode-core</span>
        <span className="arch-node__sub">Session models · SystemEvent bus · AsyncTool trait · Hooks</span>
      </div>
    </figure>
  );
}
