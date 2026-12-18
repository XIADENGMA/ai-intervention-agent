## Configuration

TOML config for notifications, Web UI, security, and timeouts. Template: `config.toml.default`.

### Config file name

- Recommended: `config.toml`
- Backward compatible: `config.jsonc`, `config.json` (auto-migrated to TOML on first load)

### Config file location & lookup order

Config path detection (first match wins):

| #   | Source                                      | Mode            | Wins when…                                                                                                                                                      |
| --- | ------------------------------------------- | --------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1   | `AI_INTERVENTION_AGENT_CONFIG_FILE` env var | (any)           | Any value is set; absolute path or directory both supported                                                                                                     |
| 2   | `AI_INTERVENTION_AGENT_DEV_MODE=1` env      | Forced **dev**  | You develop in the repo and want `./config.toml`, even when you run from outside the repo                                                                       |
| 3   | `AI_INTERVENTION_AGENT_USER_MODE=1` env     | Forced **user** | Inside the repo but want it to behave like a real install (e.g. systemd service)                                                                                |
| 4   | `UVX_PROJECT` env (legacy)                  | Forced **user** | Any non-empty value. A leftover of the Python release. The binary still honors it |
| 5   | The binary sits in a Python tool folder    | **user**        | The path of the binary has a `site-packages` or `dist-packages` folder, lies under `UV_TOOL_DIR`, `UV_CACHE_DIR`, `UV_PYTHON_INSTALL_DIR`, `PIPX_HOME` or `PIPX_LOCAL_VENVS`, or contains `/uv/tools/`, `/pipx/venvs/`, `/uvx/` or `/.cache/uv/builds-`. The Python release needed this rule. A binary from `cargo install` never matches |
| 6   | Source-checkout heuristic                   | **dev**         | A parent folder of the binary holds both `Cargo.toml` and `config.toml.default` (the repo root, for `target/release/ai-intervention-agent`), AND your shell `cwd` is inside that folder |
| 7   | Default                                     | **user** (safe) | Anything else. Never write `config.toml` into a stranger's `cwd`                                                                                               |

#### Override (all modes)

```bash
# Pin to a specific file
AI_INTERVENTION_AGENT_CONFIG_FILE=/path/to/config.toml

# Or a directory; `config.toml` gets appended automatically
AI_INTERVENTION_AGENT_CONFIG_FILE=/path/to/dir/

# Force dev mode from outside the repo (e.g. a CI shell)
AI_INTERVENTION_AGENT_DEV_MODE=1

# Force user mode while you run inside the repo (for example a systemd service that runs from /opt/aiia)
AI_INTERVENTION_AGENT_USER_MODE=1
```

If the path in `AI_INTERVENTION_AGENT_CONFIG_FILE` cannot be checked at all (it sits
in a folder you cannot enter, one part of it is too long for the file system, or
`~user` does not exist), the variable is ignored. The agent writes one `WARNING`
that names the variable and the reason, and uses the standard places from the table.
It creates nothing at the path you gave. A path that is only missing is used as
written, and the file is created there.

Rows 4 and 5 exist for old installs of the Python release. A binary that `cargo install` puts in
`~/.cargo/bin` matches neither of them and no checkout, so row 7 applies.

#### User mode (an installed binary, recommended for end users)

- Uses **only** the user config directory.
- If the file does not exist, the agent creates it from the default template that is built into the
  binary (the text of `config.toml.default`), with mode `0600`.
- It needs no environment variable.

#### Dev mode (running from a checkout)

Priority order inside dev mode:

1. `./config.toml`
2. `./config.jsonc` (backward compatible, auto-migrated)
3. `./config.json` (backward compatible, auto-migrated)
4. User config directory (same priority order)
5. If none exist, it will create `config.toml` in the user config directory.

> In the Web UI, **Settings → General** shows the path in use (**Config file**). To pin a file, set
> `AI_INTERVENTION_AGENT_CONFIG_FILE` (for example
> `~/.config/ai-intervention-agent/config.toml` on Linux).
> If both TOML and JSON siblings exist, TOML wins and siblings are logged as ignored. Delete or rename the old files once you have migrated.

### When an edit takes effect

The MCP server and the Web UI it starts each check the file's modification time every
2 seconds, so most edits reach a running installation without a restart. A few settings
are read once, when a process starts.

| Setting                                                                                                                      | When it applies                                                                                                                                                                       |
| ---------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `notification.*` (except `notification.debug`)                                                                               | Web UI: within about 2 s. A page that is already open shows a toast and keeps using the old values until you refresh it. MCP server: before every feedback request                                                                                                                  |
| `feedback.*`                                                                                                                 | MCP server: for every feedback request. Web UI: open tasks that follow the default countdown pick up `frontend_countdown` within about 2 s, once a page has loaded                   |
| `web_ui.language`                                                                                                            | Within about 2 s. A Web UI page that is already open shows a toast and keeps its language until you refresh it. The VS Code panel switches by itself                                |
| `web_ui.http_request_timeout`, `http_max_retries`                                                                            | MCP server: its HTTP client is rebuilt, so the next request uses the new values                                                                                                      |
| `web_ui.replace_older_web_ui`                                                                                                | MCP server: the next feedback request uses it                                                                                                                                         |
| `network_security.allowed_networks`, `blocked_ips`, `access_control_enabled`, `trusted_proxy_hops`, `api_token`             | The running Web UI applies the new rules within about 2 s                                                                                                                             |
| `web_ui.external_base_url`                                                                                                             | The links in notifications follow the file without a restart. The host names that the Web UI accepts are read once at start: restart the MCP server after you set it for a reverse proxy |
| `web_ui.port`, `network_security.bind_interface`, `network_security.trusted_hosts`, `mdns.*`, `web_ui.log_level`, `notification.debug` | Read once when the process starts: restart the MCP server                                                                                                                             |

Restarting the MCP server stops the Web UI that it started, and the next feedback request starts a new one with the
new values. A Web UI that outlives its MCP server (the server was killed, not stopped) keeps the old values and the
old port. Stop it too; see [Troubleshooting #1](troubleshooting.md#1-web-ui-does-not-start-port-already-in-use).

The agent writes the file when you change a setting in the Web UI or API. When the agent exits, it writes only a change that had not been saved yet, and leaves the file alone when nothing changed. Saves keep your comments and section order when the layout is safe. Dotted keys and inline tables are preserved when possible. If keeping the layout would change meaning (for example an inline table followed by another section's dotted keys), the agent rewrites the whole file without comments and logs `WARNING`. If that rewrite still cannot round-trip, nothing is written. Web UI saves debounce about 3 seconds; a concurrent hand edit wins and the pending UI change is dropped with `WARNING`. `network_security` changes (API token, access rules) save immediately on top of the file as it is then.

### Environment-variable overrides

These env vars override the matching `config.toml` values for as long as the process runs. The MCP server reads them each time it builds the Web UI settings, and `ai-intervention-agent --print-config` shows the result:

| Env var                                 | Overrides         | Type / range            | Notes                                                                                       |
| --------------------------------------- | ----------------- | ----------------------- | ------------------------------------------------------------------------------------------- |
| `AI_INTERVENTION_AGENT_WEB_UI_HOST`     | `network_security.bind_interface` | string  | The address the Web UI listens on. Typical values: `127.0.0.1` (loopback) or `0.0.0.0` (LAN / SSH-remote access) |
| `AI_INTERVENTION_AGENT_WEB_UI_PORT`     | `web_ui.port`     | int, `[1, 65535]`       | Out-of-range / non-numeric values are warned and ignored (server keeps using `config.toml`) |
| `AI_INTERVENTION_AGENT_WEB_UI_LANGUAGE` | `web_ui.language` | `auto` / `en` / `zh-CN` / `zh-TW` | The language of the push titles that the MCP server sends. The Web UI page does not read it: the page follows `web_ui.language` in `config.toml` |

Only the MCP server reads these three variables. It passes the host and the port to the Web UI that it starts. A Web UI that you start by hand with `ai-intervention-agent web` takes its host and port from its own flags and ignores them (see [`deployment.md`](deployment.md)).

A bad env value does not stop the server:

- A port that is not an integer in `[1, 65535]` is ignored with a `WARNING`, and the `config.toml` value stays.
- A language that is not in the list falls back to `auto` with a `WARNING`. The `config.toml` value is not used.
- The host is not checked. A blank value is ignored, and any other text is used as written.

The `WARNING` lines go to stderr, so you can find a typo in the log.

#### Example: SSH-remote bind on a non-default port

```bash
export AI_INTERVENTION_AGENT_WEB_UI_HOST=0.0.0.0
export AI_INTERVENTION_AGENT_WEB_UI_PORT=18080
ai-intervention-agent
```

> **Security note: binding outside loopback.** Setting
> `AI_INTERVENTION_AGENT_WEB_UI_HOST=0.0.0.0` (or any address other than
> `127.0.0.1`) lets other computers on the same network reach endpoints such as
> `/api/get-notification-config`. Their responses include private credentials,
> for example `notification.bark_device_key`. The [token wall](#token-wall) guards
> them: a client that is not on this computer gets `401` until it shows
> `network_security.api_token`. When you bind outside loopback:
>
> 1. Set `network_security.api_token`. With no token, the wall refuses every
>    client except this computer.
> 2. Set `network_security.allowed_networks` in `config.toml` to the smallest
>    network range that you trust (for example `["192.168.1.0/24"]`).
>    The default range (loopback and the private ranges `192.168.0.0/16`,
>    `10.0.0.0/8` and `172.16.0.0/12`) is **not** changed by the
>    `*_WEB_UI_HOST` environment variable. The two are separate layers.
> 3. Use an SSH tunnel (`ssh -L 18080:127.0.0.1:18080`) instead of binding to
>    `0.0.0.0`. It works the same from the remote machine, and the port is not
>    exposed at all.
> 4. The page and the token travel over plain HTTP. A computer on the same
>    network can read them. Use a network that you trust, or put TLS in front
>    ([deployment.md](deployment.md)).
> 5. `ai-intervention-agent --print-config` hides secret values, but the running
>    HTTP API does not. A client that passed the wall can read them. The API does
>    not hide them on purpose: the settings panel must read back the saved values.

#### Example: a container with a published port

Traffic reaches the Web UI through the container's own network address, not through loopback,
so the default `127.0.0.1` answers nothing from outside the container. Set the bind env
inside the container and publish the port on the host's loopback address only
(this project ships no container image):

```bash
docker run -e AI_INTERVENTION_AGENT_WEB_UI_HOST=0.0.0.0 -p 127.0.0.1:8080:8080 <your-image>
```

A `config.toml` that says `bind_interface = "0.0.0.0"` works the same way (the default only applies when the key is missing). Do not publish with a bare `-p 8080:8080`: Docker then opens the port on every address of the host, and only the token wall keeps a visitor out. The address the Web UI sees for a connection can be the gateway of the container network instead of the visitor's, and then `allowed_networks` and `blocked_ips` cannot tell visitors apart. Use an SSH tunnel to the host's loopback port, or a reverse proxy on the host that passes the visitor's address on ([deployment.md](deployment.md)).

The gateway is not this computer, so the [token wall](#token-wall) asks every visit for `network_security.api_token`, also yours. Set it in the `config.toml` of the container. Or make one with a call from inside the container, because the route answers only a caller on the computer that runs the Web UI: `docker exec <container> curl -X POST http://127.0.0.1:8080/api/system/rotate-api-token`.

#### Verifying the effective config

Two commands show what the config is:

```bash
# Local CLI: dump the merged config and the active env overrides as JSON
ai-intervention-agent --print-config | jq

# Running process: the health endpoint names the config file and the env overrides that are set
curl -s http://127.0.0.1:8080/api/system/health | jq '{config_file_path, web_ui_env_overrides}'
```

`--print-config` leaves out the `network_security` section (it is sensitive)
and shows the **merged** values: `config.toml` plus the env overrides. These
are the values that the next start of the MCP server uses. In that output,
`web_ui.host` is the address that the next start listens on (`network_security.bind_interface`,
or the env var when it is set), not the `host` key of the file. The health endpoint
does not show merged values. It shows where the config file is
(`config_file_path`) and which of the three `AI_INTERVENTION_AGENT_WEB_UI_*`
env vars are set, with their text as written (`web_ui_env_overrides`). An env
var that is set but was refused (a port that is not a number, for example)
still appears there. The `WARNING` in the log says that it was ignored. Both fields, and `build`
(the git commit), say things about this computer, so the health endpoint gives them only to a
visitor on this computer or one that shows the API token. For any other visitor they are `null`,
and the rest of the answer (`status`, `checks`) is the same.

For **Prometheus / Grafana / Datadog OpenMetrics**, scrape `/api/system/metrics`.
It returns the metrics in Prometheus 0.0.4 exposition format:

```yaml
# prometheus.yml
scrape_configs:
  - job_name: ai-intervention-agent
    metrics_path: /api/system/metrics
    static_configs:
      - targets: ["localhost:8080"]
    scrape_interval: 15s
```

Metrics use the `aiia_*` prefix. Probe failures drop lines but keep HTTP 200.

A Web UI that listens beyond this computer asks a scraper on another computer for the token ([token wall](#token-wall)). Add `authorization: {type: Bearer, credentials: <api_token>}` to the job. `/api/system/health` stays open.

#### Other env vars (already documented elsewhere)

- `AI_INTERVENTION_AGENT_LOG_LEVEL`: overrides `web_ui.log_level` in the MCP
  server and in the Web UI process (each reads it once when it starts). VS Code
  extension users tune `ai-intervention-agent.logLevel` in VS Code settings
  instead.
- `AI_INTERVENTION_AGENT_OPEN_WITH`: picks the editor used by the **Open the
  config file in an editor** button. See [`docs/troubleshooting.md`](troubleshooting.md).
- Discovery env vars (`AI_INTERVENTION_AGENT_CONFIG_FILE`, `*_DEV_MODE`,
  `*_USER_MODE`, `UVX_PROJECT`). See the [lookup table](#config-file-location--lookup-order) above.

#### Ops / debug env vars

- `AIIA_SSE_SCHEMA_VALIDATE`: checks each SSE event against its schema. The
  process reads it once at start (the Twelve-Factor way: change it only before
  you start). Values: `off` (default, no extra work), `warn` (logs each
  violation at `WARNING` and adds 1 to the counter `schema_violation_total`), `strict`
  (the same, but logs at `ERROR`, so that you can route alerts on it). In
  every mode the event is still sent, fire-and-forget, and no error is raised.
  An invalid value falls back to `off`, with one `WARNING` at start. Counters:
  `schema_violation_total` in the JSON of `/api/system/sse-stats`, and
  `aiia_sse_schema_violation_total` at `/api/system/metrics`. The metrics
  endpoint leaves the counter out while the check is `off` (omit-when-off): use
  `absent(aiia_sse_schema_violation_total)` to tell "off" from "on with zero
  violations". One event with several bad fields counts once.
- `AI_AGENT_ENABLE_SWAGGER`: a switch of the earlier Python release, which served a Swagger UI. The
  Web UI has no interactive API docs and no OpenAPI document. `GET /apidocs` and `GET /apidocs/`
  always answer with one fixed page, with the variable on or off. The variable is read **once, when the
  Web UI process starts**. `1`, `true`, `yes` and `on` (case-insensitive, surrounding spaces ignored)
  only make the start log one `WARNING` that says so.
- `AIIA_BUILD_ID`: free text (a commit hash, a CI build number) that the Web UI returns as `build_id`
  in `GET /api/capabilities`; empty when unset. Nothing else reads it.

### Auto-migration

A `config.jsonc` or `config.json` that the agent finds (by search, or through
`AI_INTERVENTION_AGENT_CONFIG_FILE`) migrates to TOML next to it: the old file is renamed
to `*.bak`, comments follow the template structure, and `mdns.enabled: null` becomes
`"auto"`. A caller that gives the config manager an explicit path (absolute, or with a folder
part) skips the migration.

### User config directory (by OS)

- Linux: `~/.config/ai-intervention-agent/`
- macOS: `~/Library/Application Support/ai-intervention-agent/`
- Windows: `%LOCALAPPDATA%\ai-intervention-agent\ai-intervention-agent\`

> **macOS legacy `~/.config/` path.** On macOS the agent uses
> `~/Library/Application Support/ai-intervention-agent/`. An older install can leave a file
> in `~/.config/ai-intervention-agent/`. The agent handles each case like this:
>
> - Only the legacy file exists: it copies the file to the standard path and renames the
>   original to `config.toml.migrated-<timestamp>`. If the copy fails, the agent logs a
>   `WARNING` with the commands to move the file by hand, and uses the legacy file for that run.
> - Both files exist and are identical: it keeps the standard path and renames the legacy file to
>   `config.toml.migrated-<timestamp>`.
> - Both files exist and differ: it uses the standard path and logs a `WARNING`. It does not
>   merge the files. Check the legacy folder yourself, then delete it.
> - Both paths lead to one file (a symlink, for example): it uses that file and skips the copy
>   and the rename.
>
> Linux is unchanged (`~/.config/` is the standard path there). The standard path on macOS
> ignores `XDG_CONFIG_HOME`, so it cannot alias the legacy path. For a custom macOS
> location, set `AI_INTERVENTION_AGENT_CONFIG_FILE`.

### File permissions

`config.toml` can hold secrets (`notification.bark_device_key`,
`network_security.api_token`). The agent creates new config-related files
as mode `0600` regardless of `umask`, including migrated configs,
`backup_config()` output, and `notification_inflight.json`.

An existing file keeps its mode on edit or save. If an older install left
`config.toml` at `0644` or `0666`, run `chmod 600 config.toml` on shared
machines. Backups and `notification_inflight.json` are tightened on each rewrite.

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

An old name applies only when the new name is absent. If both are present, the
new name wins. On load (or JSON migration) the agent copies the old value to
the new key in memory and logs `INFO`. After a Web UI/API save the file
includes filled defaults; remove the new key if you need the old alias to apply.

Values are validated and clamped on load. Unreadable values fall back to the
key default with `WARNING`; other keys in the section still apply.

## Sections

### `notification`

Controls web/sound/system/Bark notifications.

| Key                       | Type    | Default                           | Notes                                                                                                            |
| ------------------------- | ------- | --------------------------------- | ---------------------------------------------------------------------------------------------------------------- |
| `enabled`                 | boolean | `true`                            | Global switch                                                                                                    |
| `debug`                   | boolean | `false`                           | Notification-module-only log verbosity toggle (does not affect other logs). Read once when the notification manager starts: restart the MCP server to apply a change. While it is on, a failed Bark push also writes the error detail into the event metadata, and that part needs no restart |
| `web_enabled`             | boolean | `true`                            | Browser notifications                                                                                            |
| `auto_request_permission` | boolean | `true`                            | Auto request permission on page load                                                                             |
| `web_icon`                | string  | `"default"`                       | `"default"` or a custom icon URL                                                                                 |
| `web_timeout`             | number  | `5000`                            | Milliseconds, range `[1, 600000]`                                                                                |
| `system_enabled`          | boolean | `false`                           | Desktop notifications through the operating system; sent only while on. When the system refuses a notification, the agent logs an error and leaves this channel off until the process restarts. On macOS the banner comes from Terminal, and macOS does not report a refusal: see [Troubleshooting §4](troubleshooting.md) |
| `macos_native_enabled`    | boolean | `true`                            | macOS notification banner (shown by the VS Code or Cursor extension; the server only stores it)                                      |
| `sound_enabled`           | boolean | `true`                            | Sound notifications                                                                                              |
| `sound_mute`              | boolean | `false`                           | Mute sound                                                                                                       |
| `sound_file`              | string  | `"default"`                       | Sound file key/name used by the frontend (e.g. `"default"`, `"deng"`)                                            |
| `sound_volume`            | number  | `80`                              | Range `[0, 100]`                                                                                                 |
| `mobile_optimized`        | boolean | `true`                            | Kept for old configs. It does nothing, and no settings page shows it                                             |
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

An empty `bark_url` means Bark is not set up: nothing is sent. The Web UI settings page and the VS Code panel then show `https://api.day.app/push` and save it with the next change. An empty `bark_url_template` adds no link to the notification, but both screens save the default template instead of an empty value. A client that edits `config.toml` or calls the REST API directly gets exactly what it writes.

#### Bark push options

Defaults are omitted from the Bark request. Invalid values in `config.toml` fall
back per field; the REST API returns `400`. The Web UI has a fold named “More options”
above the test button. The settings panel of the VS Code extension has the same fold
(volume only for `critical`; test skips `bark_retract`).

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
| `language`             | string  | `"auto"`    | UI language: `"auto"` uses browser or VS Code locale; set `"en"`, `"zh-CN"`, or `"zh-TW"` to force. Push titles follow the same rule; without a browser, `"auto"` uses the OS display language, else English. Server error text matches the page or panel language.                                                                                                                                                       |
| `host`                 | string  | `127.0.0.1` | Not the listen address: the Web UI listens on `network_security.bind_interface` (default `127.0.0.1`) and ignores this key while that one is set, which a config merged with the defaults always has. See the host-selection rule below.                                                                                    |
| `port`                 | number  | `8080`      | Range `[1, 65535]`                                                                                                                                                                                                                                                                                                          |
| `debug`                | boolean | `false`     | **Currently has no effect**: the value is validated, but nothing reads it. The Web UI has no debug mode, whatever this is set to; for more logs raise `log_level`. The notification module has its own `debug` under `[notification]` |
| `http_request_timeout` | number  | `30`        | Seconds, range `[1, 600]`                                                                                                                                                                                                                                                                                                   |
| `http_max_retries`     | number  | `3`         | Range `[0, 20]`                                                                                                                                                                                                                                                                                                             |
| `http_retry_delay`     | number  | `1.0`       | Seconds, range `[0, 60]`. **Currently has no effect**: the value is validated, but nothing reads it. The retries of `http_max_retries` (made only when the connection to the Web UI is refused or times out) wait on a fixed schedule (0, 0.5, 1.0, 2.0 … seconds), whatever this is set to                                                                                                  |
| `log_level`            | string  | `"WARNING"` | Log level of the MCP server and of the Web UI process; each reads it once when it starts, so restart the MCP server after an edit. Case-insensitive; valid: `"DEBUG"` / `"INFO"` / `"WARNING"` / `"ERROR"` / `"CRITICAL"`. Override with env var `AI_INTERVENTION_AGENT_LOG_LEVEL` (env wins). VS Code extension users tune `ai-intervention-agent.logLevel` in VS Code settings instead (separate axis). |
| `external_base_url`    | string  | `""`        | Public Web UI base URL for notification click links, e.g. `http://ai.local:8080`. Empty falls back to mDNS (`http://{mdns.hostname}:{port}`) when mDNS is on, else to the listen address (`http://{bind_interface}:{port}`, `0.0.0.0` read as `localhost`). A loopback or wildcard result is not used for click links, so with the defaults (`127.0.0.1`, mDNS off) Bark pushes carry no link |
| `ios_a2hs_hint_dismissed` | boolean | `false`  | Dismiss state of the iOS "Add to Home Screen" banner. Set via `POST /api/system/ios-a2hs-dismiss` when the user closes the banner (Shortcuts WebView keeps no localStorage). Reset to `false` to show it again. |
| `replace_older_web_ui` | boolean | `true`    | An MCP server of a newer release stops the Web UI of an older release on its port and starts one of its own, when that Web UI is on this computer and holds no task (none waiting, none shown, none answered a moment ago). `false`: never stop it; the MCP server reuses it and logs one `WARNING` that names this key. Only the MCP server reads it, at the next feedback request. See [Troubleshooting §1](troubleshooting.md#1-web-ui-does-not-start-port-already-in-use) |

### `network_security`

Controls which interfaces the Web UI binds to and which networks can access it.

| Key                      | Type     | Default        | Notes                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| ------------------------ | -------- | -------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `bind_interface`         | string   | `127.0.0.1`    | `127.0.0.1` (the default): this computer only. `0.0.0.0`: all interfaces, which a phone or another computer needs (see [the iPhone setup](#recommended-iphone-setup-shortcuts--bark)). Any address that is not a loopback address turns on the [token wall](#token-wall)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| `allowed_networks`       | string[] | (see template) | CIDR allowlist                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| `blocked_ips`            | string[] | `[]`           | Explicit deny list                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| `trusted_hosts`          | string[] | `[]`           | Extra concrete HTTP `Host` header values to accept. The Web UI already trusts `localhost`, `127.0.0.1`, `::1`, a concrete `bind_interface`, `mdns.hostname` and the host of `web_ui.external_base_url`. When `bind_interface` is `0.0.0.0` or `::`, it also trusts each IP address that this computer's network cards have when the request arrives, so `http://<IP address of this computer>:<port>` works and keeps working after a network switch. Add an entry only for a reverse proxy, a custom DNS name, a tunnel domain or a custom `serverUrl` host in VS Code. Wildcards/suffix patterns such as `*.example.com` or `.example.com` are ignored. Do not add `0.0.0.0` or `::`; they are listen addresses, not request hosts.                                                                                                                                                                                      |
| `trusted_proxy_hops`     | integer  | `1`            | How many reverse proxies stand between visitors and the Web UI (`0`–`8`). Only a connection from the Web UI's own machine (a proxy on the same host) is asked for `X-Forwarded-For`; the client is the entry this many places from the right, because each proxy appends the address it saw and everything left of that is written by the visitor. `1`: one proxy such as nginx; `2`: CDN → nginx → Web UI; `0`: never trust the header (requests through a local proxy count as `127.0.0.1`). Access control, rate limiting and the token wall use the same address. Anything but a whole number from 0 to 8 is read as `1`, with a warning. See [Deployment](deployment.md#client-address-behind-a-reverse-proxy). |
| `access_control_enabled` | boolean  | `true`         | Enable allow/deny checks                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| `api_token`              | string   | `""`           | Optional token. It has two uses. First, the [token wall](#token-wall): while `bind_interface` is not a loopback address, a client that is not on this computer must show it, or the Web UI answers `401`. Second, the sensitive write routes such as `POST /api/system/log-level`: a caller that is not on a loopback address sends `Authorization: Bearer <token>` or `X-API-Token: <token>`. A caller on a loopback address always passes (the token wall also lets in an address of this computer's own network cards, but these routes do not). Empty (default): with a loopback `bind_interface` nothing changes, and with another one the wall refuses every client except this computer. At least 16 and at most 256 characters (a shorter token is dropped, and a longer one is cut to its first 256 characters; each is logged as a `WARNING`). Whitespace and control characters inside the token are removed, also with a `WARNING`. Generate: `openssl rand -hex 32`, or `POST /api/system/rotate-api-token` (see [Token wall](#token-wall)). See [Deployment](deployment.md#client-address-behind-a-reverse-proxy).       |
| `api_token_rotated_at`   | string   | `""`           | ISO-8601 UTC time of the last `POST /api/system/rotate-api-token`. Auto-written; `GET /api/system/api-token-info` reads it for token age. Empty = never rotated. Do not edit by hand. Bad timestamps clear to empty with warning.                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |

Wrong types usually affect one key: that key falls back with `WARNING`; the other keys of the section still apply (`blocked_ips` is the exception, see below). A `network_security` that is not a table (a string, a number, an array, an array of tables) is treated like an unreadable section. While the Web UI runs, it keeps the last good rules. On a fresh start, it accepts loopback callers only. A `blocked_ips` that is not a list, or that has an entry that is not an IP address or network, is treated the same way. Fix the file and rules recover within about 2 seconds.

**Host selection rule**:

- The MCP server starts the Web UI on the env var `AI_INTERVENTION_AGENT_WEB_UI_HOST` when it is set, otherwise on `network_security.bind_interface` (default `127.0.0.1`: this computer only; set `0.0.0.0` or a LAN address to reach it from a phone or another computer). The server never reads `web_ui.host` for this, so setting it alone does **not** change the listen address: `web_ui.host = "0.0.0.0"` does not open the Web UI to the network. Set `network_security.bind_interface = "0.0.0.0"` for that. A `config.toml` created by an earlier version has `bind_interface = "0.0.0.0"` written in it and keeps listening on all interfaces until you change that line.
- HTTP `Host` validation is separate from the IP allowlist: trusted hosts describe names the browser/proxy may use, while `allowed_networks` describes client source networks.
- By default, the Web UI accepts `localhost`, `127.0.0.1`, `[::1]`, `mdns.hostname` (default `ai.local`), the configured concrete bind host/IP, and the host from `web_ui.external_base_url`. On `0.0.0.0` or `::` it accepts the IP addresses of this computer's network cards as well. It reads them for each request, so a Wi-Fi switch needs no restart. A domain name that is not in the list is refused, which is the defence against DNS rebinding. A client that is not on this computer still needs the [token](#token-wall) when it comes by an IP address; a browser on this computer needs none.
- Browser writes also check same-origin (`403 cross_origin_write_blocked` when
  another site triggered the request). Non-browser clients without `Origin` are
  allowed. Behind nginx that rewrites `Host`, set `web_ui.external_base_url` or
  add the public host to `trusted_hosts` ([Troubleshooting §19](troubleshooting.md#19-a-button-in-the-web-ui-does-nothing-and-the-browser-shows-403-cross_origin_write_blocked)).

#### Token wall

The token wall asks a client for `network_security.api_token` when the Web UI listens beyond this computer.

- **When it is on**: the listen address is not a loopback address. For the Web UI that the MCP server starts, that is `bind_interface` or `AI_INTERVENTION_AGENT_WEB_UI_HOST`. For `ai-intervention-agent web` that you start by hand, it is `--host`. `0.0.0.0`, `::`, a LAN address and every host name except `localhost` turn it on. A loopback bind has no wall, also behind a reverse proxy on this computer.
- **Who it asks**: every client that is not on this computer. A client on this computer passes with no token: the MCP server, a browser at `http://localhost:8080` and the VS Code panel. A Web UI that listens on every address (`0.0.0.0`, `::`) also counts the addresses of this computer's network cards as this computer, so a browser on this computer that opens `http://ai.local:8080` or `http://<LAN-IP>:8080` needs no token: the operating system reports the card address as the source of such a request, and no other computer can send from it. The Web UI reads the cards for each request, so a Wi-Fi switch needs no restart. A Web UI that listens on one address does not count the cards (a program and a proxy on this computer look the same there): only loopback is this computer. Behind a proxy on this computer, the client is the visitor that `trusted_proxy_hops` picks. A request that comes by a card address and carries `X-Forwarded-For`, `Forwarded` or `X-Real-IP` is a visitor of a proxy and needs the token; let a proxy on this computer connect to `127.0.0.1`. A request from `127.0.0.1` that carries `X-Forwarded-Proto`, `Forwarded` or `X-Real-IP` but no usable `X-Forwarded-For` comes from a proxy that does not say who the visitor is. While `trusted_proxy_hops` is 1 or more, that visitor needs the token too, and the log has one `WARNING`; make the proxy send `X-Forwarded-For`. The routes that start programs or change settings of the running service keep their own rule, also for a card address: `POST /api/system/log-level`, `POST /api/system/open-config-file` and `GET /api/system/open-config-file/info` need a loopback address or the token, and `POST /api/system/rotate-api-token` and `GET /api/system/api-token-info` need a loopback address. In a browser at `http://ai.local:8080` the button that opens the config file stays off; use `http://localhost:8080` for it.
- **What stays open**: the files of the page (`/static/css/`, `/static/js/`, `/static/locales/`, `/static/lottie/`, `/fonts/`, `/icons/`, `/sounds/`), `/favicon.ico`, `/manifest.webmanifest`, `/offline.html`, `/notification-service-worker.js`, `/api/health`, `/api/system/health` and `POST /api/session`. Every other route is behind the wall, also a route that a later release adds.
- **Browsers**: a page request without a token gets the sign-in page. The visitor pastes the token, or opens `http://ai.local:8080/#token=<token>` (the browser never sends the text after `#`). The link holds the token: the page removes it from the address bar, but the browser history, a bookmark or a chat may still hold it. Paste the token into the form when that matters. `POST /api/session` with `{"token": "<token>"}` then sets the cookie `aiia_session_<port>` for 30 days (HttpOnly, `SameSite=Lax`, and `Secure` when the server reports HTTPS to the Web UI or a proxy on this computer sends `X-Forwarded-Proto: https`; see [Deployment](deployment.md#token-wall)). A new token signs every browser out: the next request is refused, and an event stream that is already open ends at its next event (within 25 seconds when nothing happens). An open page finds out at its next read of the task list (within about 30 seconds; a hidden tab, when it is shown again) and reloads itself once to the sign-in page. When the page holds text or an image of yours that a reload would lose, it keeps them, says that the sign-in has ended and waits for you to reload it. Then sign in again.
- **Scripts and proxies**: send `Authorization: Bearer <token>` or `X-API-Token: <token>`. A reverse proxy can add the header.
- **Wrong tokens**: an address that sends ten wrong tokens within 60 seconds gets `429` with `Retry-After`, also for the right token, until its oldest wrong token is 60 seconds old. No other address is affected, and neither is a client on this computer. Visitors that share one address, such as every visitor behind a container gateway, share one count: one of them can make the others wait.
- **No token set**: every client except this computer gets `401` with the error `token_not_configured`, and the start logs a `WARNING`. A Web UI on `0.0.0.0` answers on `127.0.0.1`: make a token there with `curl -X POST http://127.0.0.1:8080/api/system/rotate-api-token`. A Web UI on one LAN address does not answer on `127.0.0.1`, and the MCP server on this computer connects to that address and is refused too. Write `api_token` into `config.toml`. The Web UI applies it within about 2 seconds.
- **The MCP server**: sends `X-API-Token` when `api_token` is set and the Web UI is at an address that is not a loopback address. It never sends the token to a loopback address. When the Web UI answers `401`, `interactive_feedback` names `network_security.api_token` in its reason (from the third failure in a row on). A token that you write into `config.toml` reaches the running MCP server within about 2 seconds.
- **VS Code**: the extension cannot send a token. Set `ai-intervention-agent.serverUrl` to an address of this computer. For a Web UI on another computer, use an SSH tunnel (`ssh -L 8080:127.0.0.1:8080 <host>`) and `http://localhost:8080`.
- **Limits**: the wall encrypts nothing. Over plain HTTP, the token and the cookie are readable on the network. The wall runs after `allowed_networks` and `blocked_ips`, so those apply first.

### `mdns`

Used for `ai.local` access and LAN service discovery (DNS-SD / `_http._tcp.local`).

| Key            | Type             | Default                 | Notes                                                                                                                                                                   |
| -------------- | ---------------- | ----------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `enabled`      | boolean / string | `"auto"`                | `true` forces enable (on a loopback `bind_interface` nothing is published, and the agent logs a warning); `false` forces disable; `"auto"` = auto-detect                |
| `hostname`     | string           | `ai.local`              | mDNS hostname (once mDNS publishes, a browser on the LAN can open `http://ai.local:8080`)                                                                               |
| `service_name` | string           | `AI Intervention Agent` | DNS-SD instance name (shows up in service browsers). At most 63 bytes in UTF-8, and no control characters; otherwise mDNS is not published and the agent logs a warning |
| `auto_refresh` | boolean          | `true`                  | Publish mDNS again after the network changes or the computer wakes from sleep, so `ai.local` keeps working without a restart. `false` publishes once, at start         |

With `"auto"`, mDNS turns on when `bind_interface` is not loopback (`127.0.0.1`,
`localhost`, `::1`). The default is `127.0.0.1`, so nothing is published until you
change it. The agent picks a physical-looking IPv4. It skips the cards whose address no
other device on the network can reach: container and virtual machine bridges (`docker0`,
`br-*`, `bridge100`), tunnels (`*tun*`, `tailscale*`, the TUN of a proxy such as Surge),
macOS system interfaces (`awdl0`, `llw0`) and the `198.18.0.0/15` range that proxies use for
fake IPs. If none is left, nothing is published (see below). To publish
one fixed IP, set `network_security.bind_interface` to that IP, not to `0.0.0.0`.
A hostname conflict logs an error at startup, but the Web UI still starts (use the
IP or `localhost`). mDNS only helps clients find the service. It does not bypass
`allowed_networks` or `access_control_enabled`.

A quoted `"true"` or `"false"` works like the boolean, and so do the words `1`, `yes`,
`on`, `enabled` and `0`, `no`, `off`, `disabled` (in any case). Any other string works
like `"auto"`. The MCP server uses the same rule when it builds the link of a push.

`enabled = true` does not publish on a loopback bind either: the agent logs a warning and skips it. In that
case the click-link fallback of `web_ui.external_base_url` still uses the mDNS name, so set a LAN
`bind_interface` as well.

mDNS follows the network. When you move to another Wi‑Fi, plug a cable in or out, get a new IP address,
or wake the computer from sleep, the agent withdraws the old record within about 10 seconds and publishes
it again for the network it finds then. A publish that did not work (no network yet, or the mDNS endpoint could
not start) is tried again 10, 20, 40, 80, 160 and 320 seconds apart, then every 10 minutes until it works.
There is no limit on the number of tries. The first six failures of a run are logged and printed; the later
ones only go to the debug log. With no usable address (Wi‑Fi off, a network that has not given one yet, or only
VPN and virtual machine cards), the agent withdraws the old record, publishes nothing, and waits for an address. It never
publishes the address of a tunnel: no phone can reach it. A new network or a wake
starts the gaps again at 10 seconds. The agent publishes again with the settings it started with, so a
changed `mdns.*` value still needs a restart. `auto_refresh = false` turns all of this off: mDNS is
published once, at start.

### `feedback`

Controls how long to wait, the auto-reply and its wording, the `/` skill picker of the reply box, and the local images a question may show.

| Key                     | Type     | Default                                    | Notes                                                                                                                                                                                    |
| ----------------------- | -------- | ------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `backend_max_wait`      | number   | `600`                                      | Backend maximum wait (seconds), range `[10, 7200]`; it caps the first wait only, see the timeout rule below                                                                              |
| `frontend_countdown`    | number   | `240`                                      | Auto-reply countdown (seconds), range `[10, 3600]` (a positive value below 10 is raised to 10); `0` (or any non-positive integer) turns it off                                           |
| `resubmit_prompt` | string | `"**现在我有事出远门，请你自动的继续任务，等我回来时我要看到你还在工作，我如果回来了我会和你说，不要结束任务，不要长时间等待！！！**\n\n这是你的项目，从积极进取的角度出发，按你推荐来继续任务。\n\n- 如果出现问题，仔细分析和深度思考以及网络搜索，并且考虑边界情况，不希望出现类似的说是解决了、可以了，然后去实际测试，结果还是不行的情况，特别是非但没有解决老问题，还出现了新问题。\n- 代码和测试结果不要有 warning、error 这些信息，如果有，请修复"` | What the AI reads when nobody answered (the countdown ran out or the wait timed out) and on an error. The default says that you are away, that the AI must keep working on its own recommendation without ending the task or waiting long, that it must test for real before it calls a problem solved, and that code and test output must show no warning or error |
| `resubmit_followups`    | string[] | `[]`                                       | What the AI reads in the 2nd, 3rd, … round in a row that nobody answered; `resubmit_prompt` is the 1st (see below). `[]` = every round says `resubmit_prompt`                            |
| `resubmit_mode`         | string   | `"escalate"`                               | `"escalate"` = use the follow-ups in order, then keep the last one; `"rotate"` = `resubmit_prompt` and the follow-ups take turns                                                         |
| `prompt_suffix` | string | ``"\n\n- **禁止使用子代理！**\n- **只能通过MCP`ai-intervention-agent`对我进行询问，禁止直接询问或结束任务询问**\n- **如果调用工具发生错误，需要坚持再次使用`ai-intervention-agent`询问，而不是自作主张，直到工具调用成功**\nai-intervention-agent工具使用细节：\n- 需求不明确时使用 `ai-intervention-agent`询问澄清，提供预定义选项，提问时给出你的推荐/默认答案\n- 在有多个方案的时候，需要使用`ai-intervention-agent`询问，提问时给出你的推荐/默认答案，而不是自作主张\n- 在有方案/策略需要更新时，需要使用`ai-intervention-agent`询问，提问时给出你的推荐/默认答案，而不是自作主张\n- 即将完成请求前必须调用`ai-intervention-agent`请求反馈\n- 在没有明确通过使用`ai-intervention-agent`询问并得到可以完成任务/结束时，禁止主动结束对话/请求"`` | Text added to the end of every reply. The default starts with a blank line (the TOML escape `\n\n`), forbids subagents, and states how the AI must use the MCP server `ai-intervention-agent`: ask only through it, give a recommended answer with each question, ask for feedback before it finishes, keep trying when a call fails, and never end the chat by itself. Copy-paste it verbatim into `config.toml` (the TOML parser unescapes `\n` back to a real newline at load time). An empty string adds nothing |
| `prompt_suffix_presets` | table[]  | `[]`                                       | Replaces the text added to every reply for the tasks whose `loop_phase` / `header_label` fit (a list of tables, see below)                                                               |
| `skill_dirs`            | string[] | `["auto"]`                                 | Directories scanned by the reply box's `/` picker (see below); `"auto"` = well-known locations, `[]` turns the picker off                                                                |
| `local_image_dirs`      | string[] | `["auto"]`                                 | Folders a prompt's local images may be read from (see below); `"auto"` = the MCP client's workspace folders + the system temp dir, `[]` turns the feature off                            |

**Timeout rule**:

If `frontend_countdown <= 0`:

`backend_wait = max(backend_max_wait, 260)`

Otherwise:

`backend_wait = min(max(frontend_countdown + 40, 260), backend_max_wait)`

With the countdown off, a `backend_max_wait` below 260 acts as 260 (the key still accepts `[10, 7200]`). With the countdown on, `backend_max_wait` only caps the first wait, and the probes below then keep the backend waiting until the countdown ends. The 260 s floor is deliberate: a too-small timeout would end a task before the user can answer (see [troubleshooting.md](troubleshooting.md)).

`backend_wait` is only the first wait. When it ends, the server asks the task how
much of the frontend countdown is left. If some is left, the server waits that
long plus 40 s, and asks again after that. It asks up to 50 times.
`backend_max_wait` is a hard cap only when the countdown is off or already
exhausted. While you type in the answer box (a key within the last 10 seconds),
the web page and the VS Code panel add 60 seconds whenever 15 or fewer are left.
They hold at zero instead of submitting. A question gets at most 30 of these
additions, apart from the 3 manual extensions. Frozen tasks
(`POST /api/tasks/<id>/freeze`) still end at `backend_wait`.

The MCP server emits progress every 20 seconds so clients like Cursor can
refresh idle timeouts. CLI `agent acp` ignores progress and times out at about
60 seconds; see [troubleshooting](troubleshooting.md#20-a-call-ends-with-mcp-error--32001-request-timed-out-after-about-two-minutes).

**Prompt switching** (`resubmit_followups`, `resubmit_mode`, `prompt_suffix_presets`):

Unanswered rounds advance through `resubmit_prompt` then `resubmit_followups`
(`escalate` repeats the last line; `rotate` cycles). Human answers reset the
count per MCP process. `prompt_suffix_presets` matches `loop_phase` / `header_label`
(case-insensitive, 32 / 16 char caps) and overrides `prompt_suffix` when a row
fits. At most 20 strings or presets, 100000 chars each.

- **Editing in the page.** The Replies section of the Web UI settings has a fold named “Wording from the 2nd auto-reply” and a fold named “Different text for some questions”. The settings panel of the VS Code extension has the same two folds. `POST /api/update-feedback-config` rejects unreadable values with `400 invalid_value`. Use inline tables or `[[feedback.prompt_suffix_presets]]`, not both (remove `prompt_suffix_presets = []` before adding rows).

```toml
[feedback]
# A short wording of your own. The default is the long text of the table above.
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

**Slash picker** (`skill_dirs`): typing `/` at the start of a word in the reply box lists skills and
commands on the Web UI host. `"auto"` scans the usual `.cursor`, `.agents`,
`.claude`, and `.codex` folders under the project and under home. Other paths are directories; folders
named `commands` or `prompts` expose `*.md` commands. Cached 30 s, max 1000.
`[]` disables the picker (hot reload).

**Local images** (`local_image_dirs`): Markdown or `<img>` local paths in
`interactive_feedback` are read by the MCP server and shown in the Web UI. An
`<img src="…">` tag shows a Markdown image in its place that keeps only the tag's
`alt` text. `"auto"` uses MCP workspace roots plus the system temp dir. Only png/jpeg/gif/webp/bmp/avif
files are read. At most 8 images per prompt, 8 MB each and 16 MB together. Images stay in
memory only. `[]` disables the feature (next tool call picks up edits).

## Minimal example

```toml
[web_ui]
port = 8080

[feedback]
frontend_countdown = 240
```

## Recommended iPhone setup: Shortcuts + Bark

Your phone has to reach this computer first. The Web UI listens on `127.0.0.1` by default, which only this computer can open: set `network_security.bind_interface = "0.0.0.0"` (or this computer's LAN address) in `config.toml` and restart the MCP server. The default `allowed_networks` already lets the private networks in; read the security note under [Example: SSH-remote bind](#example-ssh-remote-bind-on-a-non-default-port) before you do.

The phone is not on this computer, so the [token wall](#token-wall) asks it for `network_security.api_token`. Make one first (`curl -X POST http://127.0.0.1:8080/api/system/rotate-api-token` on this computer, or write `api_token` into `config.toml`). A browser that opens the page signs in once and keeps the cookie. The Shortcuts web view may not keep it, so put the token in the address of the shortcut (step 3 below): `http://ai.local:8080/#token=<your api_token>` signs in at every start.

The smoothest way to open the Web UI on an iPhone is to wrap it in a
Shortcuts automation, then point [Bark](https://github.com/Finb/Bark)
notification taps straight at it. No address bar, no install, an
app-like experience:

1. Open the built-in **Shortcuts** app on your iPhone.
2. Tap **+** to create a new shortcut and name it `ai intervention agent`.
3. Add the first action: search for **URL** and enter your Web UI address
   (e.g. `http://ai.local:8080/#token=<your api_token>`).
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
