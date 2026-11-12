# Phase 12 — Remote Access: hardening follow-ups and the mahcode relay

Status: planned (agreed 2026-11-12). Nothing in this document is implemented yet.
Context: Phase 11 delivered the web client (`frontend/`), the Capacitor Android app
(`frontend/android`), the daemon-embedded web UI, CORS/WS-subprotocol auth, and
server/client security hardening. See `docs/STATE.md` (Phase 11 Units 1–13) and
`docs/security.md`.

Execution order: **Unit 12.1 → 12.2 → 12.3 (design doc) → 12.4+ (relay build)**.

---

## Unit 12.1 — Clients stop retrying on rejected tokens

Problem: the server now throttles failed auth per client IP (10 failures / 60 s →
`429` + `Retry-After` for 5 min, and the block applies even to valid tokens). A
web/Android client with a stale token that keeps reconnecting will lock out every
client behind the same home IP (phone + Mac TUI).

Work (frontend only):
- HTTP and WS clients treat `401` as terminal: stop reconnect/backoff, mark the
  server "Token rejected", open the server form to re-enter the token.
- Handle `429`: read `Retry-After`, show "Too many failed attempts, retry in N min",
  no retries until it expires.
- WS: an upgrade rejected with 401 must not enter the reconnect loop.
- Tests for both paths.

## Unit 12.2 — Secrets as files, not environment variables

Problem: in the cloud pod the daemon is PID 1, uid 1000. Agent tools run as the same
uid, so `/proc/1/environ` exposes `MAHCODE_API_TOKEN` / `WIRELLM_API_KEY` even though
`env_scrub` removes them from child process environments.

Work:
- Support `MAHCODE_API_TOKEN_FILE`, `WIRELLM_API_KEY_FILE` (and a generic
  `*_FILE` convention for provider keys); read at startup, trim, never log.
- Helm: mount `mahcode-secrets` as a read-only volume (mode 0400), drop the secret
  `env` entries; probes read the token from the file.
- Daemon calls `prctl(PR_SET_DUMPABLE, 0)` on Linux at startup so same-uid
  processes cannot read its `/proc/<pid>/environ` or memory.
- Optional follow-up: run tool subprocesses as a separate unprivileged uid.
- Tests: file-based config loading, precedence (file over env), missing-file errors.
- Update `docs/security.md` limitations section.

---

## The mahcode relay ("tiny Tailscale")

### Goal
Reach any of my machines (home MacBook, work MacBook, cloud) from any of my client
devices (Android app, future macOS app, browser, TUI) **without opening ports,
port-forwarding, VPNs or USB tunnels**, with end-to-end encryption so the relay
cannot read or tamper with traffic.

### Topology
```
Home MacBook daemon ──WSS dial-out──►            ◄──WSS── Android app
Work MacBook daemon ──WSS dial-out──►   Relay    ◄──WSS── macOS app / browser
Cloud daemon (opt.) ──WSS dial-out──►  (cloud)   ◄──WSS── mc tui --relay <machine>
```
- Daemons dial **out** to the relay and keep one persistent WSS tunnel (works behind
  any NAT, nothing exposed at home).
- Clients connect to the relay and select a machine. The relay is a **transparent
  proxy**: clients speak the normal daemon API (`/api/*`, `/api/ws`) and "think" they
  talk to the daemon; the relay just forwards over the machine's tunnel.
- Routing: `https://relay.<domain>/m/<machine-id>/api/...` (path prefix) — the
  frontend already supports arbitrary base URLs, so a relay entry is just a server
  entry with that base URL plus pairing keys.
- A machine can be both a target (runs a daemon registered with the relay) and a
  client (TUI/app connecting to other machines).

### Roles and keys
| Party | Long-term key | Stored in |
|---|---|---|
| Daemon (machine) | X25519 static keypair + relay machine credential | daemon data dir (0600) |
| Client device | X25519 static keypair | Android Keystore / macOS Keychain / secure storage |
| Relay | TLS cert only; machine credentials + device access tokens (hashed) | relay DB |

### Security model (layers)
1. **Relay access control:** each machine authenticates with its own machine key;
   each device has its own revocable access token. Rate limiting + failed-auth
   throttling as in the daemon. TLS only.
2. **End-to-end encryption app ↔ daemon:** Noise protocol (`snow` crate; IK pattern
   with known static keys, `Noise_IK_25519_ChaChaPoly_BLAKE2s`) running *inside* the
   relay WSS stream. Relay sees only opaque frames + routing metadata. A compromised
   relay cannot read, modify, or impersonate either side.
3. **Daemon-side device allowlist:** daemon only accepts Noise sessions from paired
   device public keys. Revoking a device = deleting its key on the daemon (effective
   even if the relay is compromised).
4. **Daemon's own API token still applies** inside the tunnel (defense in depth), or is
   replaced by the device key identity — decide in the design doc.
5. **Relay stores no session data**, no transcripts, no message content.

### Pairing flow
One-time, per client device:
1. `mc relay connect https://relay.<domain>` — daemon generates its keypair, registers
   the machine with the relay, opens the persistent tunnel.
2. `mc relay pair` (or TUI command / web UI button) — daemon shows a **QR code** and a
   **pairing link** with the same payload:
   `mahcode://pair?relay=<url>&machine=<id>&key=<daemon pubkey>&code=<one-time code>`
   The code is single-use and expires in ~2 min.
3. Client either **scans the QR** (Android camera) or **pastes / taps the link**
   (deep link opens the app; macOS app; `mc relay pair <link>` for TUI). Client
   generates its keypair (private key in Keystore/Keychain) and sends a pairing
   request with its public key + the code through the relay.
4. Daemon verifies the code and asks the user to confirm:
   "Pair device 'Galaxy S24'? Fingerprint 7F3A-…". The same fingerprint is shown on
   the client. On approval both sides store each other's public key.
5. Client **automatically adds** the machine to its server list
   ("Home MacBook (via relay)") — no URL or token typing.

Why it is safe: the QR/link carries the daemon's public key out-of-band (relay can't
substitute keys); single-use expiring code + human confirmation with matching
fingerprints; pasting the link through a chat app is acceptable because the code
alone cannot complete pairing without confirmation.

**Remote pairing (away from the home machine):** the new device (e.g. work MacBook)
shows a pairing request with its fingerprint; an **already-paired device** (e.g. the
phone) receives "New device wants access to Home MacBook — fingerprint …" and
approves it. Trust always flows from a device you already trust.

Device management: `mc relay devices` (list), `mc relay revoke <device>`; same in the
web UI/app settings.

### MCP / agent safety
The daemon exposes MCP tools for relay management: `relay_status`, `relay_connect`,
`relay_disconnect`, `relay_list_devices`, `relay_create_pairing`, `relay_revoke_device`.
- Read-only tools (`relay_status`, `relay_list_devices`) are freely callable.
- **Anything granting access** (`relay_connect`, `relay_create_pairing`, approving a
  pairing) **requires explicit human confirmation** in the TUI/app (permission prompt),
  or is CLI-only. An agent influenced by prompt injection must never be able to mint
  remote access to the machine.
- Revocation may be agent-callable (it only reduces access) but still logged.

### Clients
- **Android app:** "Add server → Scan QR / Paste pairing code"; deep link
  `mahcode://pair`; Noise client in TS (e.g. `@noble/curves` + `@noble/ciphers` or a
  Noise JS implementation — choose in design doc); keys in Keystore via the existing
  secure storage plugin.
- **macOS app (future):** same web UI wrapped natively (Tauri or WKWebView), keys in
  Keychain, registers `mahcode://` URL scheme.
- **TUI:** `mc relay pair <link>`, `mc tui --relay <machine>`.
- **Browser:** possible with WebCrypto/noble; keys in IndexedDB (non-extractable
  where possible).

### Resource expectations
- Idle: one WSS tunnel per machine + ping every ~25 s → a few KB/hour.
- Active session: 1–50 KB/s while streaming; history load a few hundred KB–MB once.
- LLM traffic never crosses the relay (daemon talks to providers directly).
- Relay CPU: byte forwarding + TLS → <1% of a core, ~10–20 MB RAM for a handful of
  machines/devices. Deploy as a tiny pod (0.1 CPU / 64 MB) on the existing cluster.
- Ingress: long-lived WebSockets; keepalive pings keep Traefik idle timeouts happy.
- Later improvement: paginate history loads for slow mobile links.

### Comparison with Tailscale
Tailscale: WireGuard mesh; coordination server only distributes public keys; tries
direct P2P via NAT traversal; falls back to DERP relays that forward
already-encrypted WireGuard packets (relay cannot decrypt). Our relay mirrors the
security property (E2E, keys stay on devices, relay forwards opaque bytes) but skips
P2P/NAT traversal and full IP networking — always relayed, one protocol only, far
simpler, sufficient at our traffic levels.

### Proposed implementation units (refine in Unit 12.3)
- 12.3 Design doc: wire protocol (tunnel framing, stream multiplexing for concurrent
  HTTP requests + WS streams), Noise pattern, pairing messages, relay DB schema,
  routing, threat model, failure/reconnect behavior. Plan-critic review.
- 12.4 New crate/binary `mahcode-relay` (axum + tokio-tungstenite): machine
  registration, device tokens, routing, multiplexed forwarding, throttling; Helm chart.
- 12.5 Daemon relay client: outbound tunnel, reconnect, Noise responder, device
  allowlist, `mc relay connect|pair|devices|revoke`, MCP tools with confirmation.
- 12.6 Frontend relay transport: Noise initiator, pairing UI (QR scan + paste link +
  deep link), auto-add server, device management screen.
- 12.7 Remote pairing approval from an already-paired device.
- 12.8 Security review (security-reviewer) + deploy relay to the oracle cluster
  (ask before deploying).
