# MCP Server Interoperability

Mahcode discovers MCP servers registered in Codex, OpenCode, and Claude Code when it starts an agent turn. Discovered tools are added to the manager and child-agent tool registries under namespaced names such as `mcp__codex__server__tool`. Use the built-in `mcp_status` tool to see which registrations connected or why one was skipped.

## Configuration sources

- **Codex:** project `.codex/config.toml` and `$CODEX_HOME/config.toml` (or `~/.codex/config.toml`)
- **OpenCode:** project `opencode.json` / `opencode.jsonc` and `.opencode/opencode.json[c]`; global files under `OPENCODE_CONFIG_DIR`, `XDG_CONFIG_HOME/opencode`, `~/.config/opencode`, or `~/.opencode`; `OPENCODE_CONFIG` is also read
- **Claude Code:** project `.mcp.json`, user `~/.claude.json`, and user-configured project entries in `~/.claude.json`

Project-local MCP declarations are disabled until the user trusts that exact project root. From the project directory, run:

```sh
mahcode mcp trust
```

Revoke access with `mahcode mcp untrust`. Trust decisions are stored in `trusted-mcp-projects.json` under the user's Mahcode config directory (`$XDG_CONFIG_HOME/mahcode` or `~/.config/mahcode`) and are keyed by canonical project path. Global user-owned registrations remain available without a project trust entry. Untrusted project entries do not shadow global entries.

## Transport support and limits

Local stdio servers and remote Streamable HTTP servers are supported. Stdio commands are launched as a program plus argument list, without shell evaluation. HTTP sessions reuse the negotiated MCP protocol version and session identifier. Credentials are resolved from configured environment references and omitted from status output.

Legacy SSE, interactive OAuth, and newer stateless `server/discover` are not supported. Compatibility tests use controlled stdio and HTTP fixtures; they do not launch MCP servers from the user's real configuration.
