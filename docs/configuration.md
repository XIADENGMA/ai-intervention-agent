## Configuration

AI Intervention Agent uses a **TOML** config file to configure notifications, Web UI, security, and timeouts.

Default template: `config.toml.default`.

### Config file name

- Recommended: `config.toml`
- Backward compatible: `config.jsonc`, `config.json` (auto-migrated to TOML on first load)

### Config file location & lookup order

The lookup strategy depends on how you run the MCP server. The detection runs
in this order—**first match wins**:

| #   | Source                                      | Mode            | Wins when…                                                                                                                                                      |
| --- | ------------------------------------------- | --------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1   | `AI_INTERVENTION_AGENT_CONFIG_FILE` env var | (any)           | Any value is set; absolute path or directory both supported                                                                                                     |
| 2   | `AI_INTERVENTION_AGENT_DEV_MODE=1` env      | Forced **dev**  | You're hacking inside the repo and want `./config.toml` even from outside the repo                                                                              |
| 3   | `AI_INTERVENTION_AGENT_USER_MODE=1` env     | Forced **user** | Inside the repo but want it to behave like a real install (e.g. systemd service)                                                                                |
| 4   | `UVX_PROJECT` env (legacy)                  | Forced **user** | Set by some uvx runners; back-compat                                                                                                                            |
| 5   | Auto-detected isolated runtime              | **user**        | `sys.executable` is in `~/.local/share/uv/tools/…` / `~/.local/share/pipx/venvs/…` / `~/.cache/uv/builds-…` / module is under `site-packages` / `dist-packages` |
| 6   | Repo-checkout heuristic                     | **dev**         | `pyproject.toml` + `server.py` next to `config_manager.py` AND your shell `cwd` is inside that tree                                                             |
| 7   | Default                                     | **user** (safe) | Anything else — never write `config.toml` into a stranger's `cwd`                                                                                               |

#### Override (all modes)

```bash
# Pin to a specific file
AI_INTERVENTION_AGENT_CONFIG_FILE=/path/to/config.toml

# Or a directory; `config.toml` gets appended automatically
AI_INTERVENTION_AGENT_CONFIG_FILE=/path/to/dir/

# Force dev mode from outside the repo (e.g. a CI shell)
AI_INTERVENTION_AGENT_DEV_MODE=1

# Force user mode while you're inside the repo (e.g. systemd service running from /opt/aiia)
AI_INTERVENTION_AGENT_USER_MODE=1
```

If the path in `AI_INTERVENTION_AGENT_CONFIG_FILE` cannot be examined at all (it sits in a
directory you may not enter, a name is too long for the filesystem, `~user` does not exist), the
variable is ignored with one `WARNING` that names it and the reason, and the standard location
from the table is used instead; nothing is created at the path you gave. A path that is merely
absent is used as written and the file is created there.

`UV_TOOL_DIR`, `UV_CACHE_DIR`, `PIPX_HOME`, and `PIPX_LOCAL_VENVS` are also
honoured: if `sys.executable` lives under any of those, the agent treats it as
an installed runtime even if your custom paths don't match the default
`~/.local/share/...` layout.

#### uvx / `uv tool install` / pipx mode (recommended for end users)

- Uses **only** the user config directory.
- If the file does not exist, it will create it by copying the packaged `config.toml.default`.
- `~/.local/share/uv/tools/<name>/`, `~/.local/share/pipx/venvs/<name>/`, and
  `~/.cache/uv/builds-…` are all detected automatically — you don't need to set
  any env vars.

#### Dev mode (running from the repo)

Priority order inside dev mode:

1. `./config.toml`
2. `./config.jsonc` (backward compatible, auto-migrated)
3. `./config.json` (backward compatible, auto-migrated)
4. User config directory (same priority order)
5. If none exist, it will create `config.toml` in the user config directory.

> Tip (avoid "I edited the config but nothing changed"):
> The Web UI "Settings → Config" shows the **actual config file path** used by the current process.
> If you want to force dev mode to use a specific config file, set `AI_INTERVENTION_AGENT_CONFIG_FILE` to that path, for example:
>
> - Linux: `AI_INTERVENTION_AGENT_CONFIG_FILE=~/.config/ai-intervention-agent/config.toml`
> - macOS: `AI_INTERVENTION_AGENT_CONFIG_FILE=~/Library/Application Support/ai-intervention-agent/config.toml`
> - Windows: `AI_INTERVENTION_AGENT_CONFIG_FILE=%APPDATA%/ai-intervention-agent/config.toml`

> Tip (avoid "I edited my config.jsonc but nothing changed"):
> If a directory contains both `config.toml` and `config.jsonc` (or `config.json`), TOML wins
> and the agent emits a `WARNING` log line listing the ignored siblings. Delete or rename the
> stale formats once you've migrated.

### When an edit takes effect

The MCP server and the Web UI it starts each check the file's modification time every
2 seconds, so most edits reach a running installation without a restart. A few settings
are read once, when a process starts.

| Setting                                                                                                                      | When it applies                                                                                                                                                                       |
| ---------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `notification.*`                                                                                                             | Web UI: within about 2 s. MCP server: before every feedback request                                                                                                                  |
| `feedback.*`                                                                                                                 | MCP server: for every feedback request. Web UI: open tasks that follow the default countdown pick up `frontend_countdown` within about 2 s, once a page has loaded                   |
| `web_ui.language`                                                                                                            | Within about 2 s                                                                                                                                                                      |
| `web_ui.http_request_timeout`, `http_max_retries`                                                                            | MCP server: its HTTP client is rebuilt, so the next request uses the new values                                                                                                      |
| `network_security.allowed_networks`, `blocked_ips`, `access_control_enabled`, `trusted_proxy_hops`, `api_token`             | The running Web UI applies the new rules within about 2 s                                                                                                                             |
| `web_ui.port`, `network_security.bind_interface`, `network_security.trusted_hosts`, `mdns.*`, `web_ui.log_level`                | Read once when the process starts: restart the MCP server                                                                                                                             |

Restarting the MCP server stops the Web UI it started, and the next feedback request starts
a new one with the new values. A Web UI that outlived its MCP server (the server was killed
instead of stopped) keeps its old values and its port: stop it too, see
[Troubleshooting #1](troubleshooting.md#1-web-ui-does-not-start-port-already-in-use).

The agent also writes the file when a change is made through the Web UI or the API; when the product exits, it writes only a change that had not been saved yet, and leaves the file alone when nothing changed (R1005). It writes on top of what you wrote, so comments and the order of sections stay. A file written with dotted keys (`notification.sound_volume = 80`, `notification.enabled = true`) or with a section split by another table is saved with the same values and the same layout; a section written as an inline table (`web_ui = {port = 8080}`) is saved with the same values as an ordinary `[web_ui]` section. When keeping the layout would change what the file says (an inline table followed by dotted keys of another section is the known case), the whole file is written again from the settings in force, without the comments, and the log has a `WARNING` that says so; if even that could not be read back as the same settings, nothing is written and the file stays as it was (R917). A change made through the Web UI is written about 3 seconds later; if the file was edited in the meantime, by hand or by another process, the edit wins: the change from the Web UI is dropped, the file is loaded again, and the log has a `WARNING` that names the file. A change to `network_security` (the API token, the access rules) is written at once, on top of the file as it is then (R1003).

### Environment-variable overrides

For `uvx`, Docker, systemd and other "I can't easily edit `config.toml` here"
runtimes, the following env vars override the matching `config.toml` values at
process startup. They're applied inside `get_web_ui_config()` and cached for
the 10-second TTL like any other value.

| Env var                                 | Overrides         | Type / range            | Notes                                                                                       |
| --------------------------------------- | ----------------- | ----------------------- | ------------------------------------------------------------------------------------------- |
| `AI_INTERVENTION_AGENT_WEB_UI_HOST`     | `network_security.bind_interface` | string  | The address the Web UI listens on. Typical values: `127.0.0.1` (loopback) or `0.0.0.0` (LAN / SSH-remote access) |
| `AI_INTERVENTION_AGENT_WEB_UI_PORT`     | `web_ui.port`     | int, `[1, 65535]`       | Out-of-range / non-numeric values are warned and ignored (server keeps using `config.toml`) |
| `AI_INTERVENTION_AGENT_WEB_UI_LANGUAGE` | `web_ui.language` | `auto` / `en` / `zh-CN` / `zh-TW` | Forces the Web UI language regardless of OS locale or saved preference                      |

Server runtime selection is intentionally **not** an env-var override. The
local desktop profile keeps using `WebFeedbackUI.run()`; long-running remote
deployments should start a WSGI server with
`ai_intervention_agent.web_ui_wsgi:create_app` as described in
[`deployment.md`](deployment.md).

Non-matching values are **warned, not fatal**: env overrides are a convenience
path, so a typo in your shell profile shouldn't keep the MCP server from
starting. The original `config.toml` value is preserved and a `WARNING` line
is logged to stderr so you can find the typo there.

#### Example: SSH-remote bind on a non-default port

```bash
export AI_INTERVENTION_AGENT_WEB_UI_HOST=0.0.0.0
export AI_INTERVENTION_AGENT_WEB_UI_PORT=18080
uvx ai-intervention-agent
```

> **Security note — binding to non-loopback.** Setting
> `AI_INTERVENTION_AGENT_WEB_UI_HOST=0.0.0.0` (or any non-`127.0.0.1`
> address) exposes endpoints like `/api/get-notification-config` to
> anyone on the same network. Those responses include user-specific
> credentials such as `notification.bark_device_key`. Recommended
> hardening when binding outside loopback:
>
> 1. Set `network_security.allowed_networks` in `config.toml` to the
>    minimal CIDR you actually trust (e.g. `["192.168.1.0/24"]`).
>    The default (loopback plus the private ranges `192.168.0.0/16`,
>    `10.0.0.0/8` and `172.16.0.0/12`) is **not** overridden by the
>    `*_WEB_UI_HOST` env var — they're independent layers.
> 2. Consider an `ssh -L 18080:127.0.0.1:18080` SSH tunnel instead
>    of binding to `0.0.0.0` — it gives the same UX from your remote
>    machine without exposing the port at all.
> 3. The CLI `ai-intervention-agent --print-config` auto-redacts
>    secret-like keys, but the live HTTP API does not — secret
>    redaction at the API boundary is intentionally not enabled so
>    the settings panel can round-trip existing values.

#### Example: a container with a published port

A port published by a container reaches the Web UI through the container's own network address, not through loopback, so the default `127.0.0.1` answers nothing from outside the container. Set the address inside the container and publish the port on the host's loopback address only (this project ships no container image; the command shows the two settings that matter):

```bash
docker run -e AI_INTERVENTION_AGENT_WEB_UI_HOST=0.0.0.0 -p 127.0.0.1:8080:8080 <your-image>
```

A `config.toml` that says `bind_interface = "0.0.0.0"` works the same way (the default only applies when the key is missing). Do not publish with a bare `-p 8080:8080`: Docker then opens the port on every address of the host, so anyone who can reach the host can open the page that shows the Bark device key. The access control does not make up for it: depending on the runtime and its network mode, the address the Web UI sees for a connection can be the gateway of the container network instead of the visitor's, and then `allowed_networks` and `blocked_ips` cannot tell visitors apart. To reach it from another machine, use an SSH tunnel to the host's loopback port, or a reverse proxy on the host that passes the visitor's address on ([deployment.md](deployment.md)).

#### Verifying the effective config

Two complementary observability surfaces tell the same story:

```bash
# Local CLI: dump merged config + active env overrides as JSON
ai-intervention-agent --print-config | jq

# Running process: same fields exposed by the health endpoint
curl -s http://127.0.0.1:8080/api/system/health | jq '{config_file_path, web_ui_env_overrides}'
```

Both routes deliberately omit the `network_security` section (sensitive)
and report **post-merge** values — i.e. what the process actually
bound to, not the raw `config.toml` contents. If the two views disagree
the CLI is the right answer for "next-restart behaviour" and the health
endpoint for "current process behaviour"; in steady state they match.

For **Prometheus / Grafana / Datadog OpenMetrics** ingestion, the same
data is also exposed in Prometheus 0.0.4 exposition format at
`/api/system/metrics` (R186):

```yaml
# prometheus.yml
scrape_configs:
  - job_name: ai-intervention-agent
    metrics_path: /api/system/metrics
    static_configs:
      - targets: ["localhost:8080"]
    scrape_interval: 15s
```

All metrics are prefixed `aiia_*` (process / SSE / TaskQueue / errors /
notification per-provider). Any subsystem probe failure drops the
affected metric lines but keeps the endpoint 200, so a Prometheus target
stays "up" with metric staleness rather than flipping to "red" on a
transient internal error.

#### Other env vars (already documented elsewhere)

- `AI_INTERVENTION_AGENT_LOG_LEVEL` — overrides `web_ui.log_level` in the MCP
  server and in the Web UI process (each reads it once when it starts). VS Code
  extension users tune `ai-intervention-agent.logLevel` in VS Code settings
  instead.
- `AI_INTERVENTION_AGENT_OPEN_WITH` — picks the IDE used by the "Open config
  in IDE" action. See [`docs/troubleshooting.md`](troubleshooting.md).
- Discovery env vars (`AI_INTERVENTION_AGENT_CONFIG_FILE`, `*_DEV_MODE`,
  `*_USER_MODE`, `UVX_PROJECT`) — see the [lookup table](#config-file-location--lookup-order) above.

#### Ops / debug env vars

- `AIIA_SSE_SCHEMA_VALIDATE` (R205 / Cycle 9 · F-204-1; R210 docs)
  — opt-in toggle for SSE bus emit-site schema validation. Accepted
  values: `off` (default — zero overhead, R198 historical behavior),
  `warn` (validate every emit, log violations at `WARNING` level +
  bump `_schema_violation_total` counter; emit still fanouts non-
  blocking), `strict` (same as `warn` but log violations at `ERROR`
  level so alertmanager can route severity differently; **does NOT
  raise** — `_SSEBus.emit()` is fire-and-forget and most emit-sites
  have no `try/except`). Invalid values fall back to `off` with a
  startup `WARNING`. Read **once at process startup** (Twelve-Factor
  sticky); changing the env var after start does not take effect
  until restart. Counter exposed via the `/api/system/sse-stats` JSON
  (`schema_violation_total`) and the `aiia_sse_schema_violation_total`
  Prometheus counter at `/api/system/metrics` (R207 / Cycle 10 · F-205-2,
  **omit-when-off** — use `absent(aiia_sse_schema_violation_total)` to
  distinguish "monitoring off" from "monitoring on with 0 violations").
  Multi-field violation on one emit counts as 1 (no noise inflation).
- `AI_AGENT_ENABLE_SWAGGER` — opt-in switch for the interactive API docs. `1`, `true`, `yes` and `on`
  (case-insensitive, surrounding spaces ignored) turn it on; anything else, or unset, leaves it off.
  On, the Web UI serves the Swagger UI at `/apidocs/` and the OpenAPI document at `/apispec_1.json`.
  Off (the default), it does not import `flasgger` (about 75 ms less start-up, R23.3) and `/apidocs/`
  answers with a short page that says how to switch it on and links to the [API docs](api/index.md).
  Read **once, when the Web UI process starts**. That process inherits the environment of the MCP
  server that starts it, so set the variable in the `env` of the MCP server entry and restart.
- `AIIA_BUILD_ID` — free text (a commit hash, a CI build number) that the Web UI returns as `build_id`
  in `GET /api/capabilities`; empty when unset. Nothing else reads it.

### Auto-migration

If a `config.jsonc` or `config.json` file is found via auto-discovery (not explicitly specified), it will be automatically migrated to `config.toml`:

- Original file is renamed to `config.jsonc.bak` / `config.json.bak`
- Comments are preserved using the TOML template structure
- `mdns.enabled: null` is converted to `mdns.enabled = "auto"`

### User config directory (by OS)

- Linux: `~/.config/ai-intervention-agent/`
- macOS: `~/Library/Application Support/ai-intervention-agent/`
- Windows: `%APPDATA%/ai-intervention-agent/`

> **macOS legacy `.config/` compatibility (R113 + R686 + R703)**
>
> If your macOS box also has `~/.config/ai-intervention-agent/config.toml` (left over from
> early versions, cross-platform dotfiles, or third-party scripts that hard-coded the XDG
> path), the agent always treats the standard `~/Library/Application Support/...` path as
> the source of truth:
>
> 1. **Standard + legacy both present, identical content** → use the standard path; the
>    legacy file is automatically renamed to `config.toml.migrated-<timestamp>` as a
>    backup (idempotent, removes the ambiguity once and for all).
> 2. **Standard + legacy both present, conflicting content** → use the standard path and
>    emit a `WARNING` naming the legacy file, leaving the cleanup decision to you (the
>    agent never merges or overwrites your data on its own).
> 3. **Legacy-only** → **auto-migrate**: the legacy file is copied to the standard path
>    (metadata preserved) and the original is renamed to `*.migrated-<timestamp>` as a
>    backup; the standard path is used from then on. Only if the migration fails
>    (permissions / read-only volume) does the agent temporarily fall back to the legacy
>    path with a manual migration command in the log.
>
> Linux users are not affected — `~/.config/` is the XDG standard there and the check is
> macOS-specific.
>
> **R703 guards (fixes the v1.8.2 "config never survives a restart" incident)**
>
> - **The macOS standard path is immune to `XDG_CONFIG_HOME`**: platformdirs >= 4.5.0
>   lets `XDG_CONFIG_HOME` override the Apple-standard path on macOS. If your shell
>   exports `XDG_CONFIG_HOME=~/.config`, the "standard" and legacy paths resolve to the
>   **same file**, the R686 content-equality check degenerates into a file comparing
>   itself (always true), and every startup renames the only config away and rebuilds
>   defaults. Since R703 the macOS standard path is **always**
>   `~/Library/Application Support/...`, regardless of `XDG_CONFIG_HOME`; to use a custom
>   location on macOS, set the top-priority `AI_INTERVENTION_AGENT_CONFIG_FILE` env var.
> - **Same-physical-file guard**: when the standard and legacy paths hit the same
>   physical file (e.g. dotfiles users who symlink `~/.config/ai-intervention-agent` to
>   the standard directory), the retire/migrate logic is skipped entirely and the file is
>   used as-is — the only real copy is never renamed.

### File permissions

`config.toml` can hold secrets — `notification.bark_device_key` and `network_security.api_token` — so the agent creates it readable and writable by its owner only (`0600`), whatever the process `umask` is. The same goes for the other files it writes that may carry a secret or prompt text: the `config.toml` migrated from an old `config.jsonc` / `config.json`, the backup written by `backup_config()` (it includes `api_token`), and `notification_inflight.json` (titles and bodies of notifications that have not been delivered yet).

A file that already exists keeps the mode it has: neither an edit nor a save widens or narrows it (R827). If an older version created your `config.toml` as `0644` or `0666`, run `chmod 600 config.toml` once — on a machine other people log in to, any other account can otherwise read your Bark device key and API token. The backup and `notification_inflight.json` are generated by the agent itself, so they are tightened whenever they are rewritten.

## Backward compatibility

This project keeps compatibility with older config keys:

- **feedback**
  - `timeout` → `backend_max_wait`
  - `auto_resubmit_timeout` → `frontend_countdown`
- **web_ui**
  - `max_retries` → `http_max_retries`
  - `retry_delay` → `http_retry_delay`
  - `timeout` → `http_request_timeout`
- **network_security**
  - `enable_access_control` → `access_control_enabled`

An old name is used only when the file does not contain the new one: if both are there, the new name wins, even when its value equals the default. The old key stays in the file as written; it is copied to the new name in memory when the file is loaded (and when a `config.jsonc` / `config.json` is migrated to TOML), and the log has one `INFO` line per key that says so. Note that when the agent saves the config (a setting changed through the Web UI or the API) it writes the file with every default filled in — the copied value is what gets written, so the old value survives that; a file that already has the new key at its default value cannot be told apart from one where you chose that value, so remove the new key if you want the old one to apply (R795).

Values are validated and clamped to safe ranges on load. A value that cannot be read at all (for example a boolean written as `""` or `"maybe"`) falls back to that key's default, with a warning in the log that names the key; the other keys of the same section are still validated and applied (R791).

## Sections

### `notification`

Controls web/sound/system/Bark notifications.

| Key                       | Type    | Default                           | Notes                                                                                                            |
| ------------------------- | ------- | --------------------------------- | ---------------------------------------------------------------------------------------------------------------- |
| `enabled`                 | boolean | `true`                            | Global switch                                                                                                    |
| `debug`                   | boolean | `false`                           | Notification-module-only log verbosity toggle (does not affect other logs)                                       |
| `web_enabled`             | boolean | `true`                            | Browser notifications                                                                                            |
| `auto_request_permission` | boolean | `true`                            | Auto request permission on page load                                                                             |
| `web_icon`                | string  | `"default"`                       | `"default"` or a custom icon URL                                                                                 |
| `web_timeout`             | number  | `5000`                            | Milliseconds, range `[1, 600000]`                                                                                |
| `system_enabled`          | boolean | `false`                           | Desktop notifications via `plyer` (macOS also needs `pyobjus`); sent only while on, warns at startup if unusable |
| `macos_native_enabled`    | boolean | `true`                            | macOS native notifications (primarily used by the VS Code/Cursor extension)                                      |
| `sound_enabled`           | boolean | `true`                            | Sound notifications                                                                                              |
| `sound_mute`              | boolean | `false`                           | Mute sound                                                                                                       |
| `sound_file`              | string  | `"default"`                       | Sound file key/name used by the frontend (e.g. `"default"`, `"deng"`)                                            |
| `sound_volume`            | number  | `80`                              | Range `[0, 100]`                                                                                                 |
| `mobile_optimized`        | boolean | `true`                            | Mobile UI tweaks                                                                                                 |
| `mobile_vibrate`          | boolean | `true`                            | Vibration on mobile (requires user gesture in browsers)                                                          |
| `bark_enabled`            | boolean | `false`                           | Enable Bark push                                                                                                 |
| `bark_url`                | string  | `""`                              | Must start with `http://` or `https://`                                                                          |
| `bark_device_key`         | string  | `""`                              | Required when `bark_enabled=true`                                                                                |
| `bark_icon`               | string  | `""`                              | Optional                                                                                                         |
| `bark_action`             | string  | `"none"`                          | `none` / `url` / `copy`, or an absolute `http(s)://` URL that a tap opens                                        |
| `bark_url_template`       | string  | `"{base_url}/?task_id={task_id}"` | Used when `bark_action="url"` and no explicit event URL exists. Supports `{task_id}`, `{event_id}`, `{base_url}` |
| `retry_count`             | number  | `3`                               | Retries after a Bark or system notification fails, excluding the first attempt; range `[0, 10]`                  |
| `retry_delay`             | number  | `2`                               | Seconds, range `[0, 60]`                                                                                         |
| `bark_timeout`            | number  | `10`                              | Seconds, range `[1, 300]`                                                                                        |

The Bark request goes straight to `bark_url`. It does not read `HTTP_PROXY`, `HTTPS_PROXY`, `ALL_PROXY` or the operating system's proxy settings, and there is no proxy option; see [Troubleshooting §4](troubleshooting.md#4-no-notifications-arrive-web--sound--system--bark) for a network that reaches the Internet only through a proxy.

An empty `bark_url` means Bark is not set up: nothing is sent. The Web UI settings page and the VS Code panel show `https://api.day.app/push` in that case and save it with the next change, and an empty `bark_url_template` (no link is added to the notification) is saved by both as the default template; a client that edits `config.toml` or calls the REST API directly gets exactly what it writes.

#### Bark push options

These options shape the push that Bark shows. Each one is left out of the request while it has its default value, so a configuration that sets none of them sends exactly the request it sent before (`bark_retract` is not a parameter of the push; it adds an `id` to the pushes of tasks while it is on). A value is checked when it is read: in `config.toml`, a value that Bark cannot use (a level that is not in the list, a malformed image address) falls back to the default, so one typo does not turn off the whole section; the REST API (`POST /api/update-notification-config` and `POST /api/test-bark`) refuses it with `400` and the name of the field.

The Web UI settings page has all of them in a fold named “Push options”, in the Bark section above the test button. The page checks a value before it saves it: a sound name or an image address that Bark cannot use is refused with a short warning, and the box goes back to the value that is stored. The volume box shows only while the level is `critical`, because Bark reads a volume at that level only. The test button sends the options as the boxes hold them, except `bark_retract`. The settings panel of the VS Code extension has the same fold, with the same boxes and the same checks.

| Key               | Type    | Default     | Notes                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| ----------------- | ------- | ----------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `bark_level`      | string  | `"default"` | `default` / `active` / `timeSensitive` / `passive` / `critical`. `default` sends no level (Bark uses `active`). `critical` rings even in silent mode and needs the critical-alert permission in the Bark app                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| `bark_volume`     | number  | `5`         | Range `[0, 10]`. Sent only when the level is `critical`; Bark ignores it for any other level                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| `bark_sound`      | string  | `""`        | Ringtone name such as `minuet` (letters, digits, `.`, `_`, `-`; at most 64 characters). Empty uses the ringtone chosen in the Bark app                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| `bark_call`       | boolean | `false`     | Ring for about 30 seconds instead of once                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| `bark_group`      | string  | `""`        | Notification group, at most 100 characters. Empty sends none                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| `bark_is_archive` | string  | `"default"` | `default` / `always` / `never`: whether Bark saves the push to its history. `default` leaves it to the setting in the Bark app                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| `bark_ttl`        | number  | `0`         | Seconds an archived push stays in the Bark history, range `[0, 31536000]`. `0` sends no `ttl`, because Bark reads a `ttl` of `0` or less as "do not save this push"                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| `bark_subtitle`   | string  | `""`        | The line under the title, at most 100 characters. Empty sends none                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| `bark_image`      | string  | `""`        | `http://` or `https://` address of an image to show (at most 2048 characters, no spaces). Bark waits 10 seconds for the download                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| `bark_markdown`   | boolean | `false`     | Send the prompt (its first 4000 characters) as Markdown, cut to about 3 KB so that the whole push stays under the 4096 bytes that Apple's push service accepts. Bark shows the rendered text in place of the 100-character summary. When the rest of the push (a long image address, subtitle and group) leaves less room than the summary needs, no Markdown is sent                                                                                                                                                                                                                                                                                                                                                                                           |
| `bark_retract`    | boolean | `false`     | When a task ends (answered, timed out or cancelled), take its push off the phone: a silent push deletes the notification and its entry in the Bark history. While it is on, a push that belongs to a task carries an `id`. Needs Bark 1.5.2 or later, bark-server 2.2.5 or later and "Background App Refresh" for Bark on the phone; an older server shows the deletion as an empty message. The same happens when the MCP server exits while a task is waiting (it waits at most 1.5 seconds for that). It is best effort: iOS may delay or drop a silent push, a process that is killed cannot send it, and turning Bark off leaves the pushes that are already on the phone. The test button sends a push that belongs to no task, so it is never taken back |

### `web_ui`

Controls the Web UI server and HTTP client behavior.

| Key                    | Type    | Default     | Notes                                                                                                                                                                                                                                                                                                                       |
| ---------------------- | ------- | ----------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `language`             | string  | `"auto"`    | UI language. `"auto"` auto-detects (browser `navigator.language` / VS Code `vscode.env.language`); set explicitly to `"en"`, `"zh-CN"` or `"zh-TW"` to force a locale. The title of the push for a new request (Bark, system notification, sound) follows it too; with no browser to ask, `"auto"` there means the display language of the operating system (macOS Preferred Languages, Windows UI language, else `LANGUAGE` / `LC_ALL` / `LC_MESSAGES` / `LANG`) and English when that is none of ours (R830). What the server writes back to the page or the VS Code panel (a refused answer, a rejected setting) is in the language that page or panel shows (R987)                                                                                                                                                       |
| `host`                 | string  | `127.0.0.1` | Not the listen address: the Web UI listens on `network_security.bind_interface` (default `127.0.0.1`) and ignores this key while that one is set, which a config merged with the defaults always has. See the host-selection rule below.                                                                                    |
| `port`                 | number  | `8080`      | Range `[1, 65535]`                                                                                                                                                                                                                                                                                                          |
| `debug`                | boolean | `false`     | **Currently has no effect**: the value is validated, but nothing reads it. The Web UI never runs in Flask debug mode, whatever this is set to; for more logs raise `log_level`. The notification module has its own `debug` under `[notification]` |
| `http_request_timeout` | number  | `30`        | Seconds, range `[1, 600]`                                                                                                                                                                                                                                                                                                   |
| `http_max_retries`     | number  | `3`         | Range `[0, 20]`                                                                                                                                                                                                                                                                                                             |
| `http_retry_delay`     | number  | `1.0`       | Seconds, range `[0, 60]`. **Currently has no effect**: the value is validated, but nothing reads it. The retries of `http_max_retries` wait on httpx's fixed schedule (0, 0.5, 1.0, 2.0 … seconds), whatever this is set to                                                                                                  |
| `log_level`            | string  | `"WARNING"` | Log level of the MCP server and of the Web UI process; each reads it once when it starts, so restart the MCP server after an edit. Case-insensitive; valid: `"DEBUG"` / `"INFO"` / `"WARNING"` / `"ERROR"` / `"CRITICAL"`. Override with env var `AI_INTERVENTION_AGENT_LOG_LEVEL` (env wins). VS Code extension users tune `ai-intervention-agent.logLevel` in VS Code settings instead (separate axis). |
| `external_base_url`    | string  | `""`        | Public Web UI base URL for notification click links, e.g. `http://ai.local:8080`. Empty falls back to mDNS (`http://{mdns.hostname}:{port}`) when mDNS is on, else to the listen address (`http://{bind_interface}:{port}`, `0.0.0.0` read as `localhost`). A loopback or wildcard result is not used for click links, so with the defaults (`127.0.0.1`, mDNS off) Bark pushes carry no link |
| `ios_a2hs_hint_dismissed` | boolean | `false`  | Server-side dismiss state of the iOS "Add to Home Screen" hint banner (R707). Auto-set to `true` via `POST /api/system/ios-a2hs-dismiss` when the user taps the banner's close button — persisted here because the Shortcuts "Show Web Page" WebView does not retain localStorage across sessions. Reset to `false` to show the banner again. |

### `network_security`

Controls which interfaces the Web UI binds to and which networks can access it.

| Key                      | Type     | Default        | Notes                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| ------------------------ | -------- | -------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `bind_interface`         | string   | `127.0.0.1`    | `127.0.0.1` (the default): this computer only. `0.0.0.0`: all interfaces, which a phone or another computer needs (see [the iPhone setup](#recommended-iphone-setup-shortcuts--bark))                                                                                                                                                                                                                                                                                                                       |
| `allowed_networks`       | string[] | (see template) | CIDR allowlist                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| `blocked_ips`            | string[] | `[]`           | Explicit deny list                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| `trusted_hosts`          | string[] | `[]`           | Extra concrete HTTP `Host` header values accepted by Flask `TRUSTED_HOSTS`. Defaults are derived automatically from loopback, concrete `bind_interface`, `mdns.hostname`, and `web_ui.external_base_url`. Add entries only for reverse proxies, custom DNS names, tunnel domains, or VS Code custom `serverUrl` hosts. Wildcards/suffix patterns such as `*.example.com` or `.example.com` are ignored. Do not add `0.0.0.0` or `::`; they are listen addresses, not request hosts.                        |
| `trusted_proxy_hops`     | integer  | `1`            | How many reverse proxies stand between visitors and the Web UI (`0`–`8`). Only a connection from the Web UI's own machine (a proxy on the same host) is asked for `X-Forwarded-For`; the client is the entry this many places from the right, because each proxy appends the address it saw and everything left of that is written by the visitor. `1`: one proxy such as nginx; `2`: CDN → nginx → Web UI; `0`: never trust the header (requests through a local proxy count as `127.0.0.1`). Access control and rate limiting use the same address. Anything but a whole number from 0 to 8 is read as `1`, with a warning. See [Deployment](deployment.md#client-address-behind-a-reverse-proxy). |
| `access_control_enabled` | boolean  | `true`         | Enable allow/deny checks                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| `api_token`              | string   | `""`           | Optional API token (R189 / T4). Empty = loopback-only writes (default). When set, non-loopback callers can authenticate via `Authorization: Bearer <token>` or `X-API-Token: <token>` to access write-mutation endpoints (`POST /api/system/log-level`, `POST /api/system/open-config-file`). Loopback always passes; token is an additional path, not a replacement. "Loopback" is the visitor's own address: behind a reverse proxy on the same machine it is the one the proxy wrote in `X-Forwarded-For`, so a remote visitor behind it is not ([Deployment](deployment.md#client-address-behind-a-reverse-proxy)). Min 16 chars (shorter values are dropped with a warning). Generate via `python -c "import secrets; print(secrets.token_urlsafe(32))"` |
| `api_token_rotated_at`   | string   | `""`           | R199 / Cycle 7. ISO-8601 UTC timestamp of the last `POST /api/system/rotate-api-token` invocation. Written **automatically** by the rotation endpoint; read by `GET /api/system/api-token-info` to compute "token age" for dashboards (NIST SP 800-63B recommends 30–90 day rotation). Empty string = never rotated. **Do not edit by hand**—the rotation endpoint owns this field. Malformed values (not ISO-8601, missing `Z`/`+00:00` suffix) are dropped to empty with a warning.                       |

**A value of the wrong type** does not void the file: only that key falls back to a safe value, with a `WARNING` in the log, and the other keys of the section and every other section of the file are read as written (`blocked_ips` is the exception, see below). `allowed_networks = "192.168.1.0/24"` (a string, not a list) lets in loopback only, not the default LAN ranges; entries of a list that are not strings or not valid networks are dropped, and a list with none left means loopback only. A file that does not parse at all (a TOML syntax error, a key written twice, text that is not UTF-8), or a JSON file that defines `allowed_networks` or `blocked_ips` twice, is still rejected as a whole (the other sections take the defaults at startup and keep the previous settings after an edit) and is never overwritten. `[network_security]` is never opened up by a file that cannot be read, for any reason (a file the Web UI is not allowed to read counts too), and a `network_security` that is not a table (a string, a number, an array, an array of tables) is treated the same way (the rest of the file is still read as written): while the Web UI runs, the settings that were in force stay in force until the file is fixed, so a block list is not forgotten; on a start that has no earlier settings it listens on `127.0.0.1` and lets in loopback only (the defaults also let in the private networks), and an `ERROR` in the log names the file (for a section that is not a table it also names the type that was written, never the value). A `blocked_ips` that is not a list, or that has an entry that is not an IP address or network, is treated the same way, because an entry that is dropped is an address that is no longer blocked; the `ERROR` then names `blocked_ips` and the positions of the entries that cannot be read, never what is written there. Once the file is fixed the access rules recover on their own within a couple of seconds, and the listen address on the next start. A file that is missing or empty means nothing was configured: the defaults apply, and the Web UI listens on `127.0.0.1` only; to reach it from a phone, set `bind_interface` to `0.0.0.0` yourself.

**Host selection rule**:

- The Web UI listens on the env var `AI_INTERVENTION_AGENT_WEB_UI_HOST` when it is set, otherwise on `network_security.bind_interface` (default `127.0.0.1`: this computer only; set `0.0.0.0` or a LAN address to reach it from a phone or another computer). `web_ui.host` is only a fallback for a config that has no `bind_interface`; a config merged with the defaults always has one, so setting `web_ui.host` alone does **not** change the listen address (`web_ui.host = "0.0.0.0"` does not open the Web UI to the network — set `network_security.bind_interface = "0.0.0.0"` for that). A `config.toml` created by an earlier version has `bind_interface = "0.0.0.0"` written in it and keeps listening on all interfaces until you change that line.
- HTTP `Host` validation is separate from the IP allowlist: trusted hosts describe names the browser/proxy may use, while `allowed_networks` describes client source networks.
- By default the Web UI accepts `localhost`, `127.0.0.1`, `[::1]`, `mdns.hostname` (default `ai.local`), the configured concrete bind host/IP, and the host from `web_ui.external_base_url`.
- Writes from a browser are checked against the Web UI's own origin, separately from the `Host` and IP checks above: a request that changes state (every `POST` / `PUT` / `PATCH` / `DELETE`, plus `GET /api/feedback`) is refused with `403 cross_origin_write_blocked` when the browser says another page caused it. Allowed: the browser's own `Sec-Fetch-Site: same-origin`; a client that sends neither `Origin` nor `Sec-Fetch-Site` (the MCP server, `curl`, scripts, the VS Code extension host); an `Origin` with the same host and port as `Host`, the page's own `localhost` / `127.0.0.1` origin, the VS Code webview, or the origin of `web_ui.external_base_url`. Behind a plain-HTTP reverse proxy that rewrites `Host` (nginx's default), set `web_ui.external_base_url` to the address you open in the browser, or pass the original `Host` on and list it in `trusted_hosts` (see [Troubleshooting §19](troubleshooting.md#19-a-button-in-the-web-ui-does-nothing-and-the-browser-shows-403-cross_origin_write_blocked)).

### `mdns`

Used for `ai.local` access and LAN service discovery (DNS-SD / `_http._tcp.local`).

| Key            | Type             | Default                 | Notes                                                                |
| -------------- | ---------------- | ----------------------- | -------------------------------------------------------------------- |
| `enabled`      | boolean / string | `"auto"`                | `true` forces enable; `false` forces disable; `"auto"` = auto-detect |
| `hostname`     | string           | `ai.local`              | mDNS hostname (browser can access `http://ai.local:8080`)            |
| `service_name` | string           | `AI Intervention Agent` | DNS-SD instance name (shows up in service browsers)                  |

**Default enable rule**:

- Auto-enabled when the effective bind interface is not `127.0.0.1` / `localhost` / `::1`.
- With the default `bind_interface` (`127.0.0.1`) mDNS stays off until you listen on a LAN address.

**IP auto-detection**:

- Prefers IPv4 addresses that look like physical interfaces and tries to avoid common container/VPN tunnel interfaces (e.g. `docker0`, `br-*`, `*tun*`, `tailscale*`).
- If you want to publish a specific IP, set `network_security.bind_interface` to that IP (instead of `0.0.0.0`).

**Conflict behavior**:

- If `hostname` conflicts, the server prints an error and suggests changing config, but **still starts** (you can still access via IP/localhost).

**Security note**:

- mDNS only helps with discovery/resolution; it does not bypass allow/deny access control.

### `feedback`

Controls timeouts, auto re-submit prompts, the `/` skill picker of the feedback box and the local images a prompt may show.

| Key                     | Type     | Default                                    | Notes                                                                                                                                                                                  |
| ----------------------- | -------- | ------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `backend_max_wait`      | number   | `600`                                      | Backend maximum wait (seconds), range `[10, 7200]`; it caps the first wait only, see the timeout rule below                                                                            |
| `frontend_countdown`    | number   | `240`                                      | Frontend auto-submit countdown (seconds), range `[10, 3600]`; `0` (or any non-positive integer) disables                                                                               |
| `resubmit_prompt`       | string   | `"请立即调用 interactive_feedback 工具"`   | Returned on error/timeout to encourage re-calling the tool                                                                                                                             |
| `resubmit_followups`    | string[] | `[]`                                       | What the AI reads in the 2nd, 3rd, … round in a row that nobody answered; `resubmit_prompt` is the 1st (see below). `[]` = every round says `resubmit_prompt`                          |
| `resubmit_mode`         | string   | `"escalate"`                               | `"escalate"` = use the follow-ups in order, then keep the last one; `"rotate"` = `resubmit_prompt` and the follow-ups take turns                                                       |
| `prompt_suffix`         | string   | `"\n请积极调用 interactive_feedback 工具"` | Appended to the user feedback text. Leading `\n` is a TOML-escaped newline; copy-paste verbatim into `config.toml` (the TOML parser unescapes it back to a real newline at load time). |
| `prompt_suffix_presets` | table[]  | `[]`                                       | A different suffix for the tasks whose `loop_phase` / `header_label` fit (a list of tables, see below)                                                             |
| `skill_dirs`            | string[] | `["auto"]`                                 | Directories scanned by the feedback box's `/` picker (see below); `"auto"` = well-known locations, `[]` turns the picker off                                                           |
| `local_image_dirs`      | string[] | `["auto"]`                                 | Folders a prompt's local images may be read from (see below); `"auto"` = the MCP client's workspace folders + the system temp dir, `[]` turns the feature off                          |

**Timeout rule**:

If `frontend_countdown <= 0`:

`backend_wait = max(backend_max_wait, 260)`

Otherwise:

`backend_wait = min(max(frontend_countdown + 40, 260), backend_max_wait)`

Either way the backend then waits at least 260 seconds, so a `backend_max_wait` below 260 acts as 260 (the key still accepts `[10, 7200]`). The floor is deliberate: a too-small timeout would end a task before the user can answer (see [troubleshooting.md](troubleshooting.md)).

`backend_wait` is the first wait only. When it is over, the server asks the Web UI whether the task's own countdown still has time left. It does when the countdown is longer than `backend_wait`, or when typing or an extension has lengthened it. The server then keeps waiting until the countdown ends plus 40 seconds, and asks again each time, at most 50 times. With `frontend_countdown = 1800` and `backend_max_wait = 600` a call therefore ends after about 1840 seconds, not 600: `backend_max_wait` is a hard limit only when the countdown is off or has already run out by then. While you type in the answer box (a key within the last 10 seconds), the web page and the VS Code panel add 60 seconds whenever 15 or fewer are left, and hold at zero instead of submitting; a question gets at most 30 of these, apart from the 3 manual extensions, and once they are used up the countdown submits what has been typed. When a task ends while you are still typing, the web page and the VS Code panel keep the text and offer it back above the answer box. A task frozen through the API (`POST /api/tasks/<id>/freeze`; neither front end shows a button for it) has no countdown left, so it ends at `backend_wait` like any other task: freezing stops the page from submitting, not the server from giving up.

While the call waits, the MCP server sends a progress notification every 20 seconds (`progress` is the number of seconds waited, there is no total). A client that restarts its idle timeout on progress, as the Cursor IDE does with its 120-second default, therefore keeps waiting for the whole backend wait instead of failing with `MCP error -32001: Request timed out`. Cursor's command-line agent and its `agent acp` mode do not restart on progress: their tool-call timeout is a fixed 60 seconds, so a question that waits for a person fails there after about a minute, whatever the values above are (see [troubleshooting.md](troubleshooting.md#20-a-call-ends-with-mcp-error--32001-request-timed-out-after-about-two-minutes)).

**Prompt switching (`resubmit_followups`, `resubmit_mode`, `prompt_suffix_presets`)**:

The two sentences of the loop, the one the AI reads when nobody answered and the one added to every answer, used to be a fixed string each. Both can change now.

- **What the AI reads when nobody answered.** The MCP server counts the rounds in a row that nobody answered: a wait that ran out, a task that was lost, or the countdown of the page or the VS Code panel answering with the bare `resubmit_prompt`. Round 1 says `resubmit_prompt`, round 2 says the first text of `resubmit_followups`, and so on. With `"escalate"` (the default) the last text is repeated once the list is used up; with `"rotate"` the list and `resubmit_prompt` take turns. An answer from a person (typed text, a ticked option that differs from the recommendation, an image) starts the count over. The count is kept per MCP server process, which is one AI session, and starts over when that process restarts. With no `resubmit_followups` (the default) every round says `resubmit_prompt`, as before.
- **A suffix for a kind of task.** Each entry of `prompt_suffix_presets` has `phase` (matched against the `loop_phase` of the task), `label` (matched against its `header_label`) and `suffix`. The first entry whose conditions all fit replaces `prompt_suffix` for that answer. A condition that is left out fits anything, an empty `suffix` adds nothing, and when no entry fits `prompt_suffix` is used. Matching ignores case and the white space around the value, and compares up to the length the task keeps (32 characters for `loop_phase`, 16 for `header_label`).
- At most 20 texts and 20 entries, 100000 characters each. Blank follow-ups and entries without `phase`, `label` and `suffix` are dropped.
- **Editing in the page.** The settings page of the Web UI has the three keys in its Feedback group, in two folds: a fold named “Follow-up sentences” (the mode and the list of texts) and a fold named “Suffix by kind of task” (the entries, each with boxes for `phase`, `label` and `suffix`). A row has its own buttons to move up, move down and remove, and a list saves itself like the boxes around it. What is saved reaches `config.toml` as the file would hold it: a list of tables becomes `[[feedback.prompt_suffix_presets]]` tables again, and an emptied list takes them away. The settings panel of the VS Code extension has the same two folds in its Feedback group, with the same boxes and the same checks. The route `POST /api/update-feedback-config` takes the three keys. A value it cannot read (a list of texts that is not a list of strings, a mode that is neither `escalate` nor `rotate`) answers `400 invalid_value` with the name of the key, and nothing is saved.
- A list of tables can be written inline, as below, or as `[[feedback.prompt_suffix_presets]]` tables. A file must use only one of the two for the same key, so remove the line `prompt_suffix_presets = []` before you add tables.

```toml
[feedback]
resubmit_prompt = "请立即调用 interactive_feedback 工具"
resubmit_followups = [
  "用户暂时不在。先把手头能做的事做完，再调用 interactive_feedback 工具",
  "用户仍然不在。不要停下，按最稳妥的方案继续，做完再调用 interactive_feedback 工具",
]
resubmit_mode = "escalate"
prompt_suffix_presets = [
  { phase = "review", suffix = "\n请逐条对照 success_criteria 给出证据" },
  { label = "Auth", suffix = "" },
]
```

**Slash picker (`skill_dirs`)**:

Typing `/` at the start of a line (or after a space) in the feedback box opens a picker of the agent skills and commands installed on the machine that runs the Web UI; choosing one inserts `/<name> `.

- `"auto"` expands to `.cursor/skills`, `.agents/skills`, `.claude/skills`, `.codex/skills`, `.cursor/commands` and `.claude/commands` under the working directory, then `~/.cursor/skills`, `~/.cursor/skills-cursor`, `~/.agents/skills`, `~/.claude/skills`, `~/.codex/skills`, `~/.cursor/commands`, `~/.claude/commands` and `~/.codex/prompts`. When two entries share a name, the earlier one wins.
- Any other entry is a directory: `~` is expanded, relative paths are resolved against the working directory, and missing directories are ignored. A directory named `commands` or `prompts` is read as commands (its top-level `*.md` files); every other directory is read as skills (each folder holding a `SKILL.md` with YAML front matter, nested folders included, up to four levels deep).
- A skill is inserted as `/<name>`. When the name is not a single word (for example a localized display name), the word written after `触发名:` or `trigger name:` in its `description` is used instead, then the folder name.
- Hidden from the picker: a `SKILL.md` without front matter, and skills with `user-invocable: false`.
- Only names, descriptions and a short origin label reach the browser, never file contents or absolute paths. Results are cached for 30 seconds and capped at 1000 entries.
- `skill_dirs = []` turns the picker off. Edits to `config.toml` are picked up without restarting the Web UI.

**Local images (`local_image_dirs`)**:

Write a Markdown image whose destination is a file on the machine that runs the agent, such as `![chart](/work/proj/out/chart.png)`, `![shot](docs/shot.png)`, `![x](~/Pictures/x.png)`, `<img src="shot.png">` or a `file:` URL, in the `message` of `interactive_feedback`, and the Web UI (and the VS Code panel) shows the picture.

- The MCP server, which runs next to the files, reads the image and sends its bytes with the task; the Web UI never opens a path by itself. Remote (`https:`), `data:` and `#anchor` destinations are left alone, and so is anything inside a fenced code block or inline code.
- An `<img src="…">` tag is read the same way, and the message then shows a Markdown image in its place that keeps only the tag's `alt` text (`width`, `height`, `style` and the other attributes are dropped): raw HTML in a message is shown as text, it is never run.
- `"auto"` = the workspace folders the MCP client declares (MCP `roots`; when the client declares none, the working directory, unless that is a filesystem root or your home directory) plus the system temporary directory (`/tmp`, `$TMPDIR`). Any other entry is a directory: `~` is expanded, relative paths are resolved against the working directory, and missing directories are ignored. A filesystem root (`/`, `C:\`) is never allowed.
- Roots travel over the MCP session, which the sessionless `2026-07-28` protocol does not have (it also deprecates roots), so a client that negotiates that protocol cannot be asked and falls back to the working directory and the temporary directory. Name the project folders yourself in that case, for example `local_image_dirs = ["auto", "~/work"]`.
- A path is resolved before it is checked: `..` and symlinks that lead out of an allowed folder are refused, and so are UNC (`\\server\share`) and remote `file://host/` paths.
- Only png, jpg/jpeg, gif, webp, bmp and avif files whose first bytes agree with the extension are shown (SVG is refused). At most 8 images per prompt, 8 MB each and 16 MB together.
- A reference that cannot be shown is replaced by a one-line note that says why, for example `🖼️ (image not shown: outside the allowed folders) /etc/x.png`; the agent is not told.
- The images live in the Web UI's memory only. They are never written to disk, so a task restored after a Web UI restart shows its images as missing.
- `local_image_dirs = []` turns the feature off (references stay as written). Edits to `config.toml` are picked up on the next tool call.

## Minimal example

```toml
[web_ui]
port = 8080

[feedback]
frontend_countdown = 240
```

## Recommended iPhone setup: Shortcuts + Bark

Your phone has to reach this computer first. The Web UI listens on `127.0.0.1` by default, which only this computer can open: set `network_security.bind_interface = "0.0.0.0"` (or this computer's LAN address) in `config.toml` and restart the MCP server. The default `allowed_networks` already lets the private networks in; read the security note under [Example: SSH-remote bind](#example-ssh-remote-bind-on-a-non-default-port) before you do.

The smoothest way to open the Web UI on an iPhone is to wrap it in a
Shortcuts automation, then point [Bark](https://github.com/Finb/Bark)
notification taps straight at it — no address bar, no install, an
app-like experience:

1. Open the built-in **Shortcuts** app on your iPhone.
2. Tap **+** to create a new shortcut and name it `ai intervention agent`.
3. Add the first action: search for **URL** and enter your Web UI address
   (e.g. `http://ai.local:8080`).
4. Add the second action: search for **Show Web Page** (older iOS versions
   call it "Show Web View"); it automatically consumes the URL from step 3.

Then enable Bark in the `[notification]` section of `config.toml` and point
the tap action at that shortcut:

```toml
[notification]
bark_enabled = true
bark_url = "https://api.day.app/push"   # or your self-hosted Bark server
bark_device_key = "your-device-key"
bark_action = "url"
# Tap the Bark notification → launch the shortcut → "Show Web Page" opens the Web UI
bark_url_template = "shortcuts://run-shortcut?name=ai%20intervention%20agent"
```

> `bark_url_template` accepts any `scheme://` deep link (not just
> http/https); URL-encode spaces in the shortcut name (space → `%20`).
> To open the task page directly in the browser instead, keep the default
> `{base_url}/?task_id={task_id}`.
>
> `{task_id}`, `{event_id}` and `{base_url}` are the placeholders; any other
> `{name}` stays in the URL as written. A template that cannot be rendered (a brace
> that is not closed, `{task.id}`, `{task_id[abc]}`) does not stop the push: it goes
> out without a click link, and the log carries one warning that names the template.
