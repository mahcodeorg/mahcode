# Agent Runbooks for mahcode

These runbooks are written for an AI coding agent acting on a user's machine.
If a user asks you to install mahcode, deploy a relay, or connect their phone,
follow the matching runbook step by step.

## Runbooks

| Goal | Runbook |
|---|---|
| Install mahcode CLI + daemon (macOS / Linux / Docker) | [`install.md`](install.md) |
| Deploy the relay anywhere & enroll this machine | [`relay.md`](relay.md) |
| Connect an iPhone, Android phone, or macOS app | [`phone.md`](phone.md) |

## Standing Rules for Agents

1. **Check OS and architecture first.** Run `uname -s && uname -m` before choosing
   package managers, binary targets, or service commands.
2. **Ask before installing system packages or modifying global state.** Confirm
   with the user before running `brew install`, `apt-get install`, `curl ... | sh`
   (such as `rustup`), Docker installs, or creating systemd/launchd services.
3. **Never print or paste secrets.**
   - Never `cat` token files (`~/.config/mahcode/api-token`,
     `~/.config/mahcode/relay-enroll-token`, or any `*_FILE`).
   - Never pass raw tokens on a command line when a `*_FILE` env var or
     `--enroll-token-file` flag exists.
   - Generate secrets directly into `0600` files (`umask 077; openssl rand ... > file`).
4. **Keep `local.env` and `daemon.env` secret-free.** Only store file paths
   (`MAHCODE_API_TOKEN_FILE`, `RELAY_ENROLL_TOKEN_FILE`), never raw token values.
5. **Respect human-only gates.** `mc relay pair` refuses non-TTY and agent
   subprocesses by design. Never try to automate or pipe into it — instruct the
   user to run it in their own terminal and read back the 6-digit code from their
   device.
6. **Verify after every step.** Run the verification command in the runbook and
   confirm it succeeds before reporting done.
