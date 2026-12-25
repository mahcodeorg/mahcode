# Runbook: Deploy the mahcode Relay Anywhere & Enroll a Machine

Use this runbook when the user wants to reach their `mahcode` daemon(s) from a
phone, browser, or another machine over the internet without opening home
ports or setting up a VPN.

Follow [`README.md`](README.md) rules: confirm target host/OS first, ask before
installing packages, and **never** print or paste enrollment tokens.

---

## Important Facts About `mahcode relay-server`

- **Single replica only:** The relay keeps live tunnel/client connections in
  memory and machine registrations in SQLite (`relay.db` under `--data-dir`).
  Always run **1 replica** with persistent storage.
- **Memory:** give it 256 MiB (the chart's limit). It queues up to 64 MiB for
  phones that are slow to read; this is fixed, not derived from the limit.
- **CLI flags** (`mahcode relay-server`):
  - `--host <HOST>` (default `0.0.0.0`)
  - `--port <PORT>` (default `8080`)
  - `--data-dir <PATH>` (default `/data`)
- **Environment variables:**
  - `RELAY_ENROLL_TOKEN_FILE` (**required**): path to a file containing the
    enrollment token (≥ 32 characters, whitespace trimmed). Startup fails if missing.
  - `MAHCODE_TRUSTED_PROXIES` (optional): comma-separated CIDRs allowed to set
    `X-Forwarded-For` for per-IP throttling (default: private/loopback ranges;
    set to `127.0.0.1/32` when behind a local reverse proxy).
  - `RELAY_MAX_MACHINES` (optional, default `64`).
  - `MAHCODE_RUN_AS` (optional, Linux when started as root): `uid:gid` to drop
    privileges to after reading `RELAY_ENROLL_TOKEN_FILE`.
- **Health check:** `GET /healthz` returns `200 OK` (`ok`).
- **TLS & WebSockets:** Clients require an `https://` relay URL (`wss://` for
  WebSockets). Put the relay behind a TLS-terminating reverse proxy that
  supports long-lived WebSocket connections (no short idle timeouts).

---

## Step 1: Ask the User

Before deploying, ask the user:
1. Where they want to host the relay:
   - **(a) Any VPS / Linux server with Docker + Caddy** (recommended, automatic TLS)
   - **(b) Plain binary + systemd behind an existing TLS reverse proxy**
   - **(c) A container PaaS** (persistent volume + HTTPS/WebSockets)
   - **(d) Kubernetes** (Helm chart `helm/mahcode-relay`)
2. Their public domain name pointing to that server (e.g. `relay.example.com`).

---

## Step 2: Generate the Enrollment Token (`0600`)

Run this on the machine where you are deploying (or locally and copy via `scp`
with `0600` permissions):

```bash
umask 077
mkdir -p ~/.config/mahcode
openssl rand -base64 48 | tr -d '/+=\n' > ~/.config/mahcode/relay-enroll-token
```

Keep this file on the user's workstation too — it is needed once per machine
when running `mc relay connect`. **Never print its contents.**

---

## Step 3: Deploy the Relay (Choose One)

### Option (a): Any VPS / Server with Docker + Caddy (Automatic TLS)

Prerequisites on the VPS: DNS `A`/`AAAA` record for `relay.example.com` pointing
to the VPS, ports `80` and `443` open, Docker & Docker Compose installed.

1. Check prerequisites on the VPS:
   ```bash
   command -v docker
   docker compose version
   ```
   (Ask the user before installing Docker if missing.)

2. Create a directory (e.g. `/opt/mahcode-relay`), copy the enrollment token to
   `/opt/mahcode-relay/enroll-token` (`chmod 600`), and write `Caddyfile`:

   ```caddyfile
   relay.example.com {
       reverse_proxy relay:8080
   }
   ```

3. Write `docker-compose.yml`:

   ```yaml
   services:
     relay:
       image: ghcr.io/mahcodeorg/mahcode:latest
       restart: unless-stopped
       command: ["relay-server", "--host", "0.0.0.0", "--port", "8080", "--data-dir", "/data"]
       # Start as root only to read the 0600 token file, then drop to 1000:1000
       # (MAHCODE_RUN_AS) before serving; no other capabilities.
       user: "0:0"
       cap_drop: [ALL]
       cap_add: [SETUID, SETGID]
       security_opt: ["no-new-privileges:true"]
       environment:
         RELAY_ENROLL_TOKEN_FILE: /run/secrets/enroll-token
         MAHCODE_RUN_AS: "1000:1000"
         MAHCODE_TRUSTED_PROXIES: 172.16.0.0/12,10.0.0.0/8,192.168.0.0/16
       volumes:
         - relay-data:/data
         - ./enroll-token:/run/secrets/enroll-token:ro

     caddy:
       image: caddy:2-alpine
       restart: unless-stopped
       ports:
         - "80:80"
         - "443:443"
       volumes:
         - ./Caddyfile:/etc/caddy/Caddyfile:ro
         - caddy-data:/data
         - caddy-config:/config
       depends_on:
         - relay

   volumes:
     relay-data:
     caddy-data:
     caddy-config:
   ```

4. Start and verify:
   ```bash
   docker compose up -d
   curl -fsS https://relay.example.com/healthz
   ```

---

### Option (b): Plain Binary + systemd Behind a TLS Reverse Proxy

1. Install the `mahcode` binary on the Linux server (see [`install.md`](install.md))
   and ensure it is at `/usr/local/bin/mahcode` (or `~/.cargo/bin/mahcode`).
2. Place the enrollment token at `/etc/mahcode-relay/enroll-token` (`chmod 600`,
   owned by the service user) and create `/var/lib/mahcode-relay` (`chmod 700`).
3. Create `/etc/systemd/system/mahcode-relay.service`:

   ```ini
   [Unit]
   Description=mahcode Relay Server
   After=network-online.target
   Wants=network-online.target

   [Service]
   Type=simple
   User=mahcode
   Group=mahcode
   Environment=RELAY_ENROLL_TOKEN_FILE=/etc/mahcode-relay/enroll-token
   Environment=MAHCODE_TRUSTED_PROXIES=127.0.0.1/32
   ExecStart=/usr/local/bin/mahcode relay-server --host 127.0.0.1 --port 8080 --data-dir /var/lib/mahcode-relay
   Restart=on-failure
   RestartSec=5

   [Install]
   WantedBy=multi-user.target
   ```

4. Enable and start (ask user before modifying system systemd units):
   ```bash
   sudo systemctl daemon-reload
   sudo systemctl enable --now mahcode-relay
   ```
5. Point your TLS reverse proxy (Nginx, Caddy, Traefik, etc.) at
   `http://127.0.0.1:8080` with WebSocket upgrade headers enabled and a generous
   read/idle timeout.
6. Verify:
   ```bash
   curl -fsS https://relay.example.com/healthz
   ```

---

### Option (c): Any Container PaaS (Persistent Volume + WebSockets)

Any PaaS that supports custom container images, WebSockets, TLS termination,
and a persistent disk works:

- **Image:** `ghcr.io/mahcodeorg/mahcode:latest`
- **Command / Entrypoint args:** `relay-server --host 0.0.0.0 --port 8080 --data-dir /data`
- **Port:** `8080` (HTTP + WebSockets, TLS terminated by the PaaS)
- **Instances / Replicas:** **1** (must not scale horizontally)
- **Persistent volume:** mount at `/data` (100 MiB+ is plenty for `relay.db`)
- **Secret file:** mount the enrollment token (≥ 32 chars) at
  `/run/secrets/relay/enroll-token` (`0400`) and set
  `RELAY_ENROLL_TOKEN_FILE=/run/secrets/relay/enroll-token`.
- **Health check path:** `/healthz`
- **Verify:** `curl -fsS https://relay.example.com/healthz`

---

### Option (d): Kubernetes (Helm)

If the user already has a Kubernetes cluster with Traefik + cert-manager, use
`helm/mahcode-relay` (default `image.repository=ghcr.io/mahcodeorg/mahcode`,
`persistence.size=100Mi`). See [`docs/guides/relay.md`](../guides/relay.md#2-deploy-the-relay-once)
for the full `kubectl` + `helm upgrade --install` commands.

---

## Step 4: Enroll This Machine's Daemon

On the user's local machine (where `mahcode` daemon is installed and running):

1. Check the daemon is running:
   ```bash
   mahcode server status
   ```
   (If stopped, run `mahcode server start`.)

2. Enroll with the relay:
   ```bash
   mahcode relay connect https://relay.example.com \
     --enroll-token-file ~/.config/mahcode/relay-enroll-token \
     --name "My MacBook"
   ```
   (`mc relay connect` is identical if `mc` alias is installed.)

3. Verify the tunnel is online:
   ```bash
   mahcode relay status
   ```
   Expected: state is `online`.

---

## Common Failures & Fixes

| Symptom | Cause & Fix |
|---|---|
| `curl https://relay.example.com/healthz` fails | DNS not propagated, firewall blocking 80/443, or TLS cert still issuing. Check Caddy/proxy logs. |
| `relay-server` exits on startup | `RELAY_ENROLL_TOKEN_FILE` missing, unreadable, or shorter than 32 characters. |
| `mahcode relay status` shows `connecting` / `offline` | Reverse proxy is stripping WebSocket `Upgrade` headers or closing idle connections too aggressively. |
| `mahcode relay status` shows `credential_rejected` | Relay DB was wiped or machine was removed. Run `mahcode relay disconnect --forget`, then `mahcode relay connect` again. |

---

## Never Do

- Never scale `mahcode relay-server` to more than 1 replica.
- Never print `~/.config/mahcode/relay-enroll-token` or paste it into chat.
- Never run `mahcode relay pair` yourself — see [`phone.md`](phone.md).
