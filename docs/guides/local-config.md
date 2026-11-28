# Local Configuration (`local.env`)

Settings that belong to one person or one deployment (allowed client origins, image
registry, Kubernetes context, public hostnames) live in a single git-ignored file,
`local.env`, in the repository root. The tracked repository only carries generic
defaults (`mahcode.example.com`, `relay.example.com`, `ghcr.io/mahcodeorg/mahcode`).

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
| `mahcode server install` | Copies the daemon keys (`MAHCODE_ALLOWED_ORIGINS`, `MAHCODE_DATA_DIR`, `MAHCODE_API_TOKEN_FILE`, `MAHCODE_TRUSTED_PROXIES`, `PORT`, `HOST`) from `./local.env` into `~/.config/mahcode/daemon.env`. |
| `scripts/daemon.sh` | Build/deploy environment (`MAHCODE_CODESIGN_IDENTITY`, ...); its `deploy` runs `server install`, so `local.env` changes reach the service. |
| `scripts/cloud-deploy.sh` | Deploy: `IMAGE_REPO`, `IMAGE_TAG`, `KUBE_CONTEXT`, `KUBE_NAMESPACE`, `MAHCODE_HOST`, `RELAY_HOST`, `IMAGE_PULL_SECRET`. |
| You, by hand | Client conveniences: `RELAY_URL`, `RELAY_ENROLL_TOKEN_FILE` (e.g. for `mc relay connect`). |

The daemon service never reads `local.env` directly (it is per checkout); it reads
`~/.config/mahcode/daemon.env`, described below.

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

## Service environment (`~/.config/mahcode/daemon.env`)

The launchd/systemd service (`mahcode server …`) gets its environment from this
user-level file, so it does not depend on any checkout. Format: `KEY=value` per line,
`#` comments, optional quotes.

`mahcode server install` (also run by `./scripts/daemon.sh deploy`, and by
`mahcode server start` when nothing is installed yet) refreshes the managed keys
`MAHCODE_ALLOWED_ORIGINS`, `MAHCODE_DATA_DIR`, `MAHCODE_API_TOKEN_FILE`,
`MAHCODE_TRUSTED_PROXIES`, `PORT` and `HOST` with this precedence:

1. the process environment of the `install` command
2. the existing `daemon.env`
3. `./local.env` of the current directory (or `$MAHCODE_LOCAL_ENV`)

`HOST` must be an IP address or `localhost` (a shell's `HOST=<hostname>` is ignored);
`PORT` must be a valid port. Other keys you add (for example `PATH` to override the
service's default PATH, or `WIRELLM_API_KEY_FILE`) are kept. On macOS they are rendered
into the plist, so after editing the file run `mahcode server restart` (it re-renders
the plist when the file changed); on Linux the unit reads it via `EnvironmentFile=`.
Like `local.env`, it must hold only paths to secrets (`*_FILE`), never values;
`install` warns about secret-looking keys.

The service does not inherit your interactive shell: API keys exported in `~/.zshrc`
are not visible to the daemon or the tools its agents run. Put provider keys in
`~/.config/mahcode/config.toml` or reference secret files.

## macOS: privacy prompts under launchd

macOS attributes privacy prompts ("would like to control this Mac", Accessibility,
Automation, Files & Folders, ...) to the *responsible process*. Under launchd that is
the daemon itself — and MCP servers it spawns (e.g. `macos-mcp`, `yab-browser`) inherit
it. No terminal hand-off is needed.

On macOS `mahcode server install` therefore runs the daemon from its own app bundle,
`~/Library/Application Support/mahcode/mahcode Agent.app` (bundle id
`dev.mahcode.agent`, background-only, no Dock icon). The launchd plist points at
`mahcode Agent.app/Contents/MacOS/mahcode serve ...`, and System Settings lists the
daemon as **mahcode Agent** — distinct from the **mahcode** Mac app. `install`
(also run by `./scripts/daemon.sh build` and `deploy`) copies `~/.cargo/bin/mahcode`
into the bundle and re-signs it only when the binary's SHA-256, the icon or the
signing identity changed, so the signature stays identical otherwise.
`mahcode server status` shows the bundle path and its signature.

Grants are tied to the bundle's code signature. Create a stable identity once with
`scripts/macos-signing-setup.sh` (it writes `MAHCODE_CODESIGN_IDENTITY` and
`MAHCODE_CODESIGN_KEYCHAIN` to `local.env`); the bundle is then signed with it
(hardened runtime, Apple Events entitlement; the keychain is unlocked with its `kc-pass`
file first), and grants persist across updates. The identity used is remembered next to
the bundle (`mahcode Agent.signing`), so `mahcode server restart` from any directory
keeps it. Without an identity the bundle is ad-hoc signed and `install` warns that macOS
will ask again after every update.

Grant the permission once to **mahcode Agent**:

1. **System Settings → Privacy & Security → Accessibility**: enable **mahcode Agent**
   (use **+** and pick `~/Library/Application Support/mahcode/mahcode Agent.app` if it is
   not listed yet; ⇧⌘G in the file picker accepts the path).
2. **Privacy & Security → Automation**: when prompted, allow **mahcode Agent** to control
   the apps your tools drive (System Events, the browser, ...).
3. Older builds ran the daemon as the bare `mahcode` binary. Its stale **mahcode** entry
   (the one with a terminal icon, not the Mac app) can be removed with **—**.

### Troubleshooting: macOS Sequoia TCC code requirement mismatch

If macOS Sequoia repeatedly prompts with:
> *"mahcode" would like to control this Mac and access your data*

even though the toggle in **System Settings → Privacy & Security → Accessibility**
(*Device Control and Data Access*) is already **ON**:

1. **Root cause:** The TCC database entry was recorded when the binary had a previous signature
   (or ad-hoc CDHash). macOS detects a signature mismatch against its cached TCC entry (`Failed
   to match existing code requirement for subject ...`). Flipping the toggle does not update
   the cached code requirement in TCC.db.
2. **Resolution:** Select **mahcode Agent** (or the stale **mahcode** CLI entry) in **System Settings → Privacy & Security → Accessibility**,
   click the **`—` (minus)** button to remove the stale entry, and re-launch. Approving the
   prompt once saves the current stable signature into TCC permanently.
