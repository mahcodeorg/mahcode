# Claude Code engine: long-lived login token

mahcode runs Claude Code sessions by starting the local `claude` CLI. By
default each `claude` process uses the CLI's own login (macOS Keychain item
`Claude Code-credentials`, or `~/.claude/.credentials.json`).

## Why sessions can suddenly need `/login`

The CLI's normal login holds a short-lived access token (about 8 hours) and a
refresh token that is replaced on every refresh. mahcode often runs several
`claude` processes at once (one per active session, plus session titling and
the model-list probe). When the access token expires, several of them can
refresh at the same moment; the ones that lose the race present a refresh
token that was already replaced, and the login can be revoked. Every Claude
Code session then fails until you run `claude` and `/login` again — typically
about 8–10 hours after the last login.

## Fix: a token from `claude setup-token`

`claude setup-token` creates an OAuth token for your Claude subscription that
is valid for about one year and is never refreshed, so the race cannot happen.

1. Run `claude setup-token` and copy the printed token (`sk-ant-oat01-…`).
2. Make it available to mahcode in **one** of these ways:

   | Where | How |
   |-------|-----|
   | Shell profile | `export CLAUDE_OAUTH_TOKEN=sk-ant-oat01-…` (or `CLAUDE_CODE_OAUTH_TOKEN`) in `~/.zprofile` / `~/.zshrc` |
   | Secret file | Put the token alone in `~/.config/mahcode/secrets/claude-oauth-token` (`chmod 600`), or point `CLAUDE_CODE_OAUTH_TOKEN_FILE` at another file |
   | Daemon env | Export `CLAUDE_CODE_OAUTH_TOKEN` / `CLAUDE_OAUTH_TOKEN` in the environment that starts `mahcode serve` |

3. Restart the daemon (`./scripts/reload-all.sh`, or `mahcode server restart`).
   The token is resolved once per daemon run.

## How mahcode finds it

On first use the daemon looks, in order, at:

1. `CLAUDE_CODE_OAUTH_TOKEN`, then `CLAUDE_OAUTH_TOKEN`, in its own environment.
2. The file named by `CLAUDE_CODE_OAUTH_TOKEN_FILE`, else
   `~/.config/mahcode/secrets/claude-oauth-token`.
3. The same two variables as exported by your login shell
   (`$SHELL -l -i -c …`). The background service (launchd / systemd) never
   reads your shell profile itself, so this step is what picks up an
   `export` in `~/.zprofile` or `~/.zshrc`.

When a token is found, every `claude` process mahcode starts (sessions,
titles, model probe) gets it as `CLAUDE_CODE_OAUTH_TOKEN`, which the CLI uses
instead of its Keychain login. The daemon log shows
`using long-lived Claude Code OAuth token source=…` once; the token value is
never logged or stored by mahcode. Do not put the token value in
`~/.config/mahcode/daemon.env` — that file is for non-secret settings only;
use the secret file instead.

Notes:

- Remove the token (and restart the daemon) to go back to the CLI's own login.
- When the token expires after a year, run `claude setup-token` again and
  replace it.
- The Claude usage/quota display still queries the usage endpoint using the
  CLI's own login when it is valid. When the CLI login is missing, expired,
  empty, or unreadable and a long-lived token is configured, mahcode does not
  send the long-lived token to the usage endpoint; it keeps serving cached live
  usage from running Claude Code sessions with a neutral message
  (`Live usage updates while Claude Code is running`) instead of reporting the
  login as expired.
