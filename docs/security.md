# Security

This document describes the threat model of the `mahcode` daemon, the
protections it applies, and how to deploy it safely when it is reachable from
the internet (for example in Kubernetes behind a Traefik ingress).

## Threat model

**The API token is remote code execution.** Anyone who holds
`MAHCODE_API_TOKEN` can create sessions and drive an agent whose `shell` tool
runs arbitrary commands as the daemon user, read and write files in any
workspace, and spend the configured provider credentials. Treat the token like
an SSH private key for the daemon's account.

Assets worth protecting:

- the API token itself;
- provider/gateway credentials in the daemon environment
  (`WIRELLM_API_KEY`, `*_API_KEY`, ...);
- the workspace files and the daemon host/pod.

Attackers considered:

- unauthenticated internet clients guessing or brute-forcing the token;
- malicious web pages trying to drive the daemon through the user's browser
  (CSRF, DNS rebinding, cross-origin WebSockets, clickjacking);
- a prompt-injected or misbehaving model trying to exfiltrate secrets through
  its tools;
- passive observers of logs (proxy/ingress access logs).

Out of scope: an attacker who already holds the token (they have RCE by
design), a compromised host, and malicious MCP servers the operator chose to
configure.

## Protections

### Authentication

- Non-loopback binds refuse to start without `MAHCODE_API_TOKEN`, and then
  every `/api/*` route (REST, WebSocket, MCP) requires
  `Authorization: Bearer <token>`. `/api/v1/*` always requires it.
- Tokens are compared in constant time.
- Browsers authenticate the WebSocket with the subprotocol entry
  `mahcode.bearer.<token>` next to `mahcode.v1`. The `?access_token=` query
  parameter is **not** accepted: query strings are written to proxy and
  ingress access logs.
- Unauthenticated WebSocket upgrades are rejected with `401` before the
  upgrade happens.
- At startup the daemon logs a warning when the token is shorter than 32
  characters (it still starts so existing deployments keep running).

### Failed-authentication throttling

After **10** `401` responses within **60 s** from one client, every protected
request from that client gets `429 too_many_auth_failures` with
`Retry-After` for **5 minutes** — including requests that carry the correct
token, so guessing cannot continue during the block. Successful requests never
count. IPv6 clients are grouped by `/64`. State is in memory, capped at 10,000
clients (stale entries are pruned first, then the least recently seen
unblocked entry is evicted), and resets on restart.

A client whose stored token is wrong (for example after a rotation) and keeps
reconnecting will trip the limit; it recovers 5 minutes after the last block
started once it uses the new token.

### Client address behind a reverse proxy

The TCP peer of a daemon behind Traefik is the ingress pod, so the client
address comes from `X-Forwarded-For` — but only when the peer is a trusted
proxy. `MAHCODE_TRUSTED_PROXIES` is a comma-separated list of IPs/CIDRs:

| Value | Meaning |
| --- | --- |
| unset (default) | trust loopback and private ranges: `127.0.0.0/8`, `::1`, `10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16`, `fc00::/7` |
| `""` (empty) | trust no proxy; always use the TCP peer |
| `10.42.0.0/16,10.43.0.10` | trust only those networks |

The default fits Kubernetes, where the daemon is reachable only through the
ingress over the cluster network. If the daemon port is reachable directly
from a private network you do not control (shared LAN, VPN), narrow the list
to the ingress pod CIDR; otherwise a host on that network can choose its
throttling identity via `X-Forwarded-For`.

The client is the right-most `X-Forwarded-For` hop that is not itself a
trusted proxy, so values a client prepends to the header are ignored. The
same trust rule decides whether `X-Forwarded-Proto: https` is believed.

### Cross-origin and browser protections

- Cross-origin requests to `/api/ws` and unsafe methods are rejected unless
  the origin is listed in `MAHCODE_ALLOWED_ORIGINS` (exact match; `*` only
  with a token). See [session-api.md](session-api.md).
- Every response carries `X-Content-Type-Options: nosniff`,
  `Referrer-Policy: no-referrer`, `X-Frame-Options: DENY`, and
  `Content-Security-Policy: frame-ancestors 'none'`.
- HTML pages (the embedded Web UI and the status page) carry:

  ```text
  default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline';
  img-src 'self' data: blob: https:; font-src 'self' data:;
  connect-src 'self' https: wss: http://localhost:* http://127.0.0.1:* ws://localhost:* ws://127.0.0.1:*;
  object-src 'none'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'
  ```

  The Vite bundle loads one module script and one stylesheet from
  `./assets/`, has no inline scripts, and uses a `data:` favicon; inline
  `style` attributes from React need `'unsafe-inline'` for styles only.
- `Strict-Transport-Security: max-age=31536000` is sent when the request came
  through a trusted proxy with `X-Forwarded-Proto: https` (the daemon has no
  TLS listener of its own).
- Inbound WebSocket messages and frames are capped at 8 MiB.

### Secret scrubbing for tool subprocesses

Processes started on behalf of the agent do not inherit credentials from the
daemon environment. This covers the `shell` tool, image helpers used by the
`read` tool, stdio MCP servers, and the managed web-provider (DonSeTch)
binary. Removed variables:

- exact: `MAHCODE_API_TOKEN`, `WIRELLM_API_KEY`, `MAHCODE_ORACLE`;
- patterns (case-insensitive): `*_API_KEY`, `*_API_TOKEN`, `*_ACCESS_TOKEN`,
  `*_SECRET*`, `*_PASSWORD*`, and `OPENAI_*`, `ANTHROPIC_*`, `GEMINI_*`,
  `OPENROUTER_*` names containing `KEY`.

Everything else (`HOME`, `PATH`, `SSH_AUTH_SOCK`, `GIT_*`, ...) is kept so git
and build tools keep working. To deliberately expose a variable to tools, list
its exact name in `MAHCODE_TOOL_ENV_PASSTHROUGH` (comma-separated). An MCP
server configured with an explicit `env` map still receives those configured
values; only inherited ones are scrubbed.

This is defense in depth, not a sandbox: the shell runs as the daemon user and
can read any file that user can (including config files that hold keys, and
`/proc/<daemon-pid>/environ` on Linux when permitted). Keep secrets out of
files readable by the daemon user where possible.

## Deployment checklist

1. **Generate a long random token** (at least 32 characters):

   ```sh
   openssl rand -base64 48 | tr -d '/+='
   ```

   The output contains only letters and digits, so it is also valid in the
   WebSocket subprotocol.
2. **Store it in a Kubernetes Secret** (the Helm chart reads `api-token` and
   `wirellm-api-key` from `existingSecret`, default `mahcode-secrets`), never
   in `values.yaml` or the image.
3. **Serve only over TLS.** Terminate HTTPS at the ingress (Traefik
   `IngressRoute` with a certificate) and do not expose the Service through a
   `NodePort` or `LoadBalancer` that bypasses it.
4. **Set allowed origins narrowly**: `MAHCODE_ALLOWED_ORIGINS=https://localhost`
   for the Capacitor Android app; add others only when needed. Avoid `*`.
   The Web UI served by the daemon is same-origin and needs no entry.
5. **Review trusted proxies.** The default suits a cluster where only the
   ingress can reach the pod; otherwise set `MAHCODE_TRUSTED_PROXIES` to the
   ingress pod CIDR.
6. **Keep credentials out of tool reach.** Prefer provider keys in the
   environment (scrubbed) over files in workspaces; do not add secrets to
   `MAHCODE_TOOL_ENV_PASSTHROUGH` unless a tool truly needs them.
7. **Rotating the token**: update the Secret and restart the deployment, then
   update every client (TUI config, browser, Android app):

   ```sh
   kubectl -n <ns> create secret generic mahcode-secrets \
     --from-literal=api-token="$(openssl rand -base64 48 | tr -d '/+=')" \
     --from-literal=wirellm-api-key="<existing key>" \
     --dry-run=client -o yaml | kubectl apply -f -
   # Deployment name is the chart fullname: the release name if it contains
   # "mahcode", otherwise <release>-mahcode.
   kubectl -n <ns> rollout restart deployment/<fullname>
   ```

   Old clients will receive `401` and, if they retry aggressively, `429` for
   up to 5 minutes.

## Known limitations

- **Single shared token.** All clients use the same bearer token; there are no
  per-device tokens, scopes, or revocation. Revoking one device means rotating
  the token for everyone.
- **Throttling is per daemon instance and in memory**; it resets on restart
  and is not shared between replicas. Clients sharing one NAT address share a
  throttle bucket.
- **No sandbox for tools.** Secret scrubbing hides environment variables
  only; the agent can still read files and reach the network as the daemon
  user.
- **Static Web UI files are public** (they contain no secrets); only `/api/*`
  is protected.
