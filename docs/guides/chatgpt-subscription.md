# ChatGPT subscription models

mahcode can use the documented Sign in with ChatGPT plan inference flow. This
is separate from an OpenAI API key. A ChatGPT Business or Codex subscription
does not by itself guarantee direct-use eligibility; sign-in must grant the
`chatgpt.tokens.use.direct` permission.

## Connect an account

```sh
mahcode auth login
mahcode auth status
```

The login opens a browser and returns to a temporary loopback callback on
`127.0.0.1`. Credentials are stored in the user's mahcode config directory
with owner-only file permissions. To remove them, run:

```sh
mahcode auth logout
```

## Choose a model explicitly

The account catalog is read-only and does not change mahcode configuration or
the TUI picker:

```sh
mahcode auth models
```

Copy a slug from that list into the config yourself. For example, replace
`<slug-from-list>` with an exact slug:

```toml
default_model = "chatgpt/<slug-from-list>"

[models."chatgpt/<slug-from-list>"]
name = "My ChatGPT model"
```

If you don't want a default, omit `default_model`; the model remains available
for explicit selection in the TUI. Only entries under `[models]` are usable.
Signing in or listing the account catalog never adds models automatically.
Because the daemon WebSocket does not yet authenticate clients, configuring
any `chatgpt/<slug>` model also requires `server_host` to be a loopback IP,
such as `127.0.0.1` (the default) or `::1`. A wildcard or network-facing bind
is rejected at daemon startup while a ChatGPT model is configured.
