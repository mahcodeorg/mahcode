# Remote Access with the mahcode Relay

The relay lets your client devices (mobile apps — iOS via invite-only TestFlight, Android as a self-built debug APK — browser, or locally built macOS app) reach a mahcode
daemon running on your own machines — a home MacBook, a work laptop, a cloud pod —
**without opening ports, port-forwarding, VPNs or USB tunnels**.

```
Home MacBook daemon ──WSS (dial-out)──►┌─────────┐◄──WSS── iOS / Android app
Work laptop daemon  ──WSS (dial-out)──►│  relay  │◄──WSS── browser / macOS app
                                       └─────────┘
```

- Each daemon keeps **one outbound** WebSocket tunnel to the relay, so it works behind
  any NAT and nothing is exposed at home.
- Clients connect to the relay and pick a machine. Traffic between client and daemon is
  **end-to-end encrypted** (Noise `IK_25519_ChaChaPoly_BLAKE2s`). The relay forwards
  opaque bytes; it cannot read, modify, or impersonate either side.
- LLM traffic never crosses the relay — the daemon talks to providers directly.

Wire-level details: [`docs/plans/phase12-relay-design.md`](../plans/phase12-relay-design.md).
Security properties and limitations: [`docs/security.md`](../security.md#remote-access-through-the-relay-phase-12).

---

## 1. Concepts

| Term | Meaning |
|---|---|
| **Relay** | `mahcode relay-server`: public rendezvous service (same binary/image as the daemon). Stores no session data. |
| **Enrollment token** | Shared secret that lets a daemon *register* as a machine on the relay. Only used once per machine by `mc relay connect`; never stored by the daemon. |
| **Machine** | A daemon registered with the relay. Gets a `machine_id` + machine secret (kept in `<data_dir>/relay/`). |
| **Device** | A paired client (phone, browser, Mac app). Holds its own X25519 key and a relay token. Revocable per device. |
| **Pairing** | One-time, human-confirmed exchange that trusts a device: QR / link → 6-digit code typed on the machine. |

Paired devices do **not** use the daemon's `MAHCODE_API_TOKEN`; their identity is the
paired key. Remote callers are denied relay management routes (connect, disconnect,
pairing) — those only work from the machine itself.

---

## 2. Deploy the relay (once)

You can deploy the relay **anywhere** that runs a single container or binary behind
HTTPS/WebSockets — a VPS with Docker + Caddy, a plain systemd service, a PaaS with
a persistent volume, or Kubernetes. See the agent-ready runbook for all options:
[`docs/agents/relay.md`](../agents/relay.md).

Below are the Kubernetes (Helm) instructions for a k3s/Traefik cluster with
cert-manager. The relay is a tiny single-replica service (0.1 CPU / 64 MB) whose
chart lives in `helm/mahcode-relay/`.

Deployment settings (image registry, kube context, namespace, hostnames, pull secret)
live in your git-ignored `local.env`; see [Local configuration](local-config.md). The
examples below use `relay.example.com` and a kube context named `my-cluster`.

### 2.1 Image

The relay ships inside the normal mahcode image. CI publishes it as the public
multi-arch image `ghcr.io/mahcodeorg/mahcode:latest` (`.github/workflows/images.yml`),
so the default chart values need no build and no pull secret — deploy with
`--no-build`. To run your own build instead, `scripts/cloud-deploy.sh` builds and
pushes `$IMAGE_REPO:$IMAGE_TAG` for you; manually:

```bash
docker buildx build --platform linux/arm64 \
  -t ghcr.io/mahcodeorg/mahcode:latest \
  --push -f Dockerfile .
```

### 2.2 Create the enrollment token secret

Generate the token **into a local file** (0600) and create the Kubernetes secret from
that file — never paste the token on the command line or into chat:

```bash
umask 077
openssl rand -base64 48 | tr -d '/+=\n' > ~/.config/mahcode/relay-enroll-token

kubectl --context my-cluster -n mahcode create secret generic mahcode-relay-secrets \
  --from-file=enroll-token="$HOME/.config/mahcode/relay-enroll-token"
```

The token must be at least 32 characters. Keep the local copy: you need it each time you
register a new machine.

### 2.3 Install the chart

Set `RELAY_HOST` (and the other deploy settings) in `local.env`, point DNS at the
cluster ingress, then:

```bash
./scripts/cloud-deploy.sh relay              # build + push image, then deploy the relay
./scripts/cloud-deploy.sh relay --no-build   # deploy only
./scripts/cloud-deploy.sh relay --dry-run    # print commands + `helm template`, change nothing
```

The script runs `helm upgrade --install mahcode-relay helm/mahcode-relay` with
`--set image.repository/image.tag/ingress.host/imagePullSecrets` taken from `local.env`,
followed by a rollout restart and status check. Without the script:

```bash
helm upgrade --install mahcode-relay helm/mahcode-relay \
  -n mahcode --kube-context my-cluster \
  --set ingress.host=relay.example.com \
  --set image.repository=ghcr.io/mahcodeorg/mahcode
```

Key values:

| Value | Default | Purpose |
|---|---|---|
| `ingress.host` | `relay.example.com` | Public hostname (Traefik IngressRoute + cert-manager `letsencrypt-prod` certificate). |
| `image.repository` | `ghcr.io/mahcodeorg/mahcode` | Image to run (`IMAGE_REPO` in `local.env`). |
| `imagePullSecrets` | `[]` | Registry pull secrets (`IMAGE_PULL_SECRET` in `local.env`). |
| `existingSecret` | `mahcode-relay-secrets` | Secret with key `enroll-token`, mounted 0400 at `/run/secrets/relay/enroll-token`. |
| `runAs` | `1000:1000` | Process drops to this uid:gid after reading the token and marks itself non-dumpable. |
| `trustedProxies` | `10.42.0.0/16` | CIDRs whose `X-Forwarded-For` is trusted for per-IP throttling (k3s pod network). |
| `maxMachines` | `64` | Registration limit. |
| `persistence.size` | `100Mi` | PVC holding `relay.db` (machines, hashed tokens). |

### 2.4 Verify

```bash
kubectl --context my-cluster -n mahcode get pods -l app.kubernetes.io/name=mahcode-relay
kubectl --context my-cluster -n mahcode get certificate mahcode-relay-cert
curl -fsS https://relay.example.com/healthz   # → ok
```

### Running the relay without Kubernetes

```bash
RELAY_ENROLL_TOKEN_FILE=/path/to/enroll-token \
MAHCODE_TRUSTED_PROXIES=127.0.0.1/32 \
mahcode relay-server --host 127.0.0.1 --port 8080 --data-dir /var/lib/mahcode-relay
```

Put it behind a TLS-terminating reverse proxy that supports long-lived WebSockets. Clients
require `https://` relay URLs. Environment variables:

| Variable | Required | Meaning |
|---|---|---|
| `RELAY_ENROLL_TOKEN_FILE` | yes | Path to the enrollment token (≥ 32 chars, trimmed). Startup fails if missing. |
| `MAHCODE_TRUSTED_PROXIES` | no | Comma-separated CIDRs allowed to set `X-Forwarded-For`. |
| `RELAY_MAX_MACHINES` | no | Default 64. |
| `MAHCODE_RUN_AS` | no | `uid:gid` to drop to after startup (Linux, when started as root). |
| `MAHCODE_APNS_KEY_FILE`, `MAHCODE_APNS_KEY_ID`, `MAHCODE_APNS_TEAM_ID` | no | APNs `.p8` key and its ids; all three turn Apple pushes on. |
| `MAHCODE_FCM_SERVICE_ACCOUNT_FILE` | no | Firebase service account JSON; turns Android pushes on. |
| `MAHCODE_PUSH_APP_IDS` | no | App ids pushes may go to. Default `dev.mahcode.app,dev.mahcode.native`. |

## Push notifications

The store keys live only in the relay. A daemon connected to this relay sends it the device
tokens, the kind of the event, an opaque session id and a title (`mahcode`, or the session
title when the device asked for it); the relay writes the fixed English sentence itself.
A relay without keys answers that it cannot send, and daemons then send nothing.

A session that is open only in the terminal UI does not count as being looked at, so it can
still give a push.

With the Helm chart, put the key files into a Secret of your own (never into values or git)
and name it:

```bash
kubectl -n mahcode create secret generic mahcode-relay-push \
  --from-file=apns-key.p8=/path/to/AuthKey_XXXXXXXXXX.p8 \
  --from-file=fcm-service-account.json=/path/to/service-account.json

helm upgrade --install mahcode-relay helm/mahcode-relay -n mahcode --reuse-values \
  --set push.existingSecret=mahcode-relay-push \
  --set push.apns.keyId=XXXXXXXXXX --set push.apns.teamId=YYYYYYYYYY \
  --set push.fcm.enabled=true
```

An empty `push.existingSecret` turns push off. APNs is on when `keyId` and `teamId` are set,
FCM when `push.fcm.enabled` is true. The files are read at start, so restart the relay after
changing the Secret.

Limits per registered machine (in memory, reset by a restart): 16 devices per request,
titles of 80 characters, 60 notifications a minute, 1000 a day, 32 different device tokens
a day.

---

## 3. Connect a machine (once per machine)

On the machine whose daemon you want to reach (the daemon must be running —
`mc server start`, or `mc` starts it on demand):

```bash
mc relay connect https://relay.example.com \
  --enroll-token-file ~/.config/mahcode/relay-enroll-token \
  --name "Home MacBook"
```

With `RELAY_URL` and `RELAY_ENROLL_TOKEN_FILE` set in `local.env`, the same command is
`(set -a; . ./local.env; mc relay connect "$RELAY_URL" --enroll-token-file "$RELAY_ENROLL_TOKEN_FILE" --name "Home MacBook")`.

- `--name` is the label shown on paired devices (default: hostname).
- The enrollment token is read once to register and is **not** stored. The daemon keeps
  its own machine credential and static key in `<data_dir>/relay/` (dir 0700, files 0600;
  `<data_dir>` defaults to `~/.local/share/mahcode`, override with `MAHCODE_DATA_DIR`).
- The tunnel reconnects automatically (backoff 1 s → 60 s) and is restarted on every
  daemon start. Set `MAHCODE_RELAY_DISABLED=1` to keep it off for one daemon run.

Check it:

```bash
mc relay status      # state should be "online"
```

Relay connections need no CORS setting (the relay does not check `Origin`). Direct,
non-relay connections from the Android or macOS app do: put
`MAHCODE_ALLOWED_ORIGINS=https://localhost,mahcode-app://app` in `local.env` and restart
the daemon from your own terminal (see [Local configuration](local-config.md)).

For a cloud/k8s daemon, run the same command inside the pod (with the token file copied
in temporarily) or from a machine that can reach its API; the relay state lives in the
daemon's data volume.

---

## 4. Pair a device

Pairing must be done by a human at the machine's terminal. `mc relay pair` refuses to run
without an interactive TTY and refuses inside agent tool processes, so an AI agent can
never grant itself remote access.

1. On the machine:
   ```bash
   mc relay pair
   ```
   It prints a QR code, a `mahcode://pair?...` link, and an expiry (5 minutes, single use).
2. On the device:
   - **iOS / Android app:** *Servers → Pair via relay → Scan QR code*, or paste the link (tapping
     a `mahcode://pair` link opens the pairing screen directly). Tap **Pair**.
   - **Browser / macOS app:** *Servers → Pair via relay*, paste the link, tap **Pair**.
3. The device shows its **fingerprint** and a **6-digit code**. The terminal shows the
   device name, platform and fingerprint. Check that the fingerprints match, then type the
   6-digit code into the terminal to approve (press Enter to reject).
4. The device adds the machine automatically as **"<machine name> (via relay)"** and
   connects. Keys and the relay token are stored in the device's secure storage (Android
   Keystore / macOS Keychain / browser storage).

Sending the link through a chat app is acceptable: the code is single-use, expires, and
approval still needs the 6-digit code from the device in front of you.

---

## 5. Manage devices

```bash
mc relay devices                 # list paired devices (id, name, platform, last seen)
mc relay revoke <id|name-prefix> # revoke one device
```

Revocation deletes the device's key on the daemon immediately (effective even if the
relay is unreachable or compromised), closes its live streams, and revokes its relay
token. The device then shows "This device's access was revoked. Pair again." Paired devices are also
listed in the app's server settings.

MCP exposes only `relay_status`, `relay_list_devices` and `relay_revoke_device`; nothing
that grants access.

---

## 6. Disconnect or remove a machine

```bash
mc relay disconnect            # stop the tunnel (keeps registration and devices)
mc relay disconnect --forget   # unregister from the relay and delete local relay state + all devices
```

After `--forget`, use `mc relay connect` again (with the enrollment token) and re-pair
devices.

---

## 7. Troubleshooting

| Symptom | Cause / fix |
|---|---|
| `mc relay status` → `credential_rejected` | Machine credential no longer valid on the relay (relay DB reset or machine removed). Run `mc relay disconnect --forget`, then `mc relay connect` again. |
| `mc relay status` → `connecting` / `offline` | Relay unreachable; check `curl https://<relay>/healthz` and the ingress/certificate. |
| App: "Machine is offline" (close `4503`) | The machine's daemon is not running or its tunnel is down. Start the daemon; the app retries automatically. |
| App: "access was revoked. Pair again." (`4401`/`4403`) | Device was revoked, or the daemon lost its state. Pair again. |
| App: throttled (`4429`) | Too many failed attempts from this IP (10 / 60 s → 5 min block). Wait; the app will not retry until then. |
| `mc relay pair` refuses to start | Must run in an interactive terminal, not via an agent, script or pipe. |
| Pairing shows `expired` / `busy` | Code older than 5 minutes or already used. Run `mc relay pair` again. |
| Relay restarted | Tunnels and clients reconnect automatically; open pairing windows are lost (re-run `mc relay pair`). |
