# Local Configuration (`local.env`)

Settings that belong to one person or one deployment (allowed client origins, image
registry, Kubernetes context, public hostnames) live in a single git-ignored file,
`local.env`, in the repository root. The tracked repository only carries generic
defaults (`mahcode.example.com`, `relay.example.com`, `ghcr.io/example/mahcode`).

```bash
cp local.env.example local.env
chmod 600 local.env
$EDITOR local.env
```

`local.env` uses plain `KEY=value` shell syntax (no `export`). Values may reference other
variables, for example `RELAY_URL=https://$RELAY_HOST` or `$HOME/...`.

## Who reads it

| Script | Uses |
|---|---|
| `scripts/daemon.sh` | Daemon runtime: `MAHCODE_ALLOWED_ORIGINS`, `PORT`, `HOST`, `MAHCODE_DATA_DIR`, `MAHCODE_API_TOKEN_FILE`. Prints which file it loaded on `start`/`restart`. |
| `scripts/cloud-deploy.sh` | Deploy: `IMAGE_REPO`, `IMAGE_TAG`, `KUBE_CONTEXT`, `KUBE_NAMESPACE`, `MAHCODE_HOST`, `RELAY_HOST`, `IMAGE_PULL_SECRET`. |
| You, by hand | Client conveniences: `RELAY_URL`, `RELAY_ENROLL_TOKEN_FILE` (e.g. for `mc relay connect`). |

A daemon spawned on demand by `mc` does not read `local.env`; start it with
`./scripts/daemon.sh start` when you need these settings.

Use `MAHCODE_LOCAL_ENV=/path/to/file` to load a different file.

## Precedence

1. Variables already set in your shell environment
2. `local.env`
3. Script and chart defaults

So `KUBE_CONTEXT=staging ./scripts/cloud-deploy.sh --dry-run` overrides the file for one run.

## No secret values

Never put tokens, passwords or keys in `local.env`. Keep each secret in its own `0600`
file and put only its **path** in `local.env` (`MAHCODE_API_TOKEN_FILE`,
`RELAY_ENROLL_TOKEN_FILE`). Kubernetes secrets are referenced by name
(`IMAGE_PULL_SECRET`, the charts' `existingSecret`).

## Cloud deploy

```bash
./scripts/cloud-deploy.sh                    # build + push image, deploy daemon and relay
./scripts/cloud-deploy.sh daemon --no-build  # redeploy only the daemon, reuse the image
./scripts/cloud-deploy.sh relay              # only the relay
./scripts/cloud-deploy.sh --dry-run          # print commands and `helm template` output; changes nothing
```

The script builds `linux/arm64` with `docker buildx` and pushes `$IMAGE_REPO:$IMAGE_TAG`,
runs `helm upgrade --install` for `helm/mahcode` (host `$MAHCODE_HOST`) and/or
`helm/mahcode-relay` (host `$RELAY_HOST`) with `--set` for the image, ingress host (used
by the Traefik IngressRoute and the cert-manager certificate `dnsNames`), namespace and
pull secret, then restarts the deployment and waits for the rollout. It fails early and
names any missing setting. It never commits or pushes git changes.
`scripts/publish_and_deploy.sh` is kept as an alias.

## macOS: start the daemon from your own terminal

On macOS, permission prompts ("X would like to control this Mac", file access, and so
on) are attributed to the app that launched the daemon process. Start or restart the
daemon from the terminal app you use every day (Ghostty, iTerm, Terminal):

```bash
./scripts/daemon.sh restart
```

Do not start it from a coding-agent shell (Claude Code, mahcode tool calls, CI). The
prompts would then name that agent, and grants would attach to it instead of your
terminal.

### Daemon started from an agent shell (macOS)

`./scripts/daemon.sh start|restart` detects an agent shell (`CLAUDECODE` or
`MAHCODE_TOOL_PROCESS` set) and hands the start over to your terminal app
(`MAHCODE_LAUNCH_TERMINAL`, default `Ghostty`) via `open -na <app> --args -e ...`.
The daemon then inherits that app's privacy permissions, so tools it runs (web
search, browser automation) never trigger "ClaudeCode would like to control this
Mac" prompts. Set `MAHCODE_DAEMON_DIRECT=1` to bypass the hand-off.
