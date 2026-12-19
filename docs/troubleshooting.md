# Troubleshooting

> Chinese: [`troubleshooting.zh-CN.md`](troubleshooting.zh-CN.md)

This page lists common runtime problems. Each entry gives the symptom, the cause and the fix.
For support channels and escalation, see [`SUPPORT.md`](../.github/SUPPORT.md).

> To see more detail, set `web_ui.log_level = "DEBUG"` in `config.toml`, or set
> `AI_INTERVENTION_AGENT_LOG_LEVEL=DEBUG` (the variable wins over the file), and restart the MCP
> server. In VS Code, set `ai-intervention-agent.logLevel` to `debug`.
> Reproduce the problem once and copy the last 20–30 lines of stderr or of the Output panel.
>
> Most log lines of the MCP server are in Chinese. The log of the Web UI mixes English and Chinese
> lines. This page quotes each line as it appears and adds an English gloss in quotation marks to
> the Chinese ones. The Web UI that the MCP server starts writes its log to `logs/web_ui.log`
> next to `config.toml`.

**By area:** Web UI → §1, 3, 5, 7, 8, 19, 21, 22, 24 · VS Code extension → §2, 11, 14, 15, 22 ·
Notifications → §4, 8 · MCP client → §16, 20 · Configuration → §6, 17, 18, 19, 23, 24
(details in [`configuration.md`](configuration.md)) · Install / CI → §9, 10, 26 ·
Release → §12 · Performance → §15 ([`performance.md`](performance.md)) ·
Monitoring payloads → §13 ([`observability/README.md`](observability/README.md)).

## 1. Web UI does not start (port already in use)

**Symptom**: No question appears, and the tool returns within seconds. The MCP log shows
`端口 127.0.0.1:8080 已被占用（health-check 未识别为本服务）。` ("port 127.0.0.1:8080 is in use; the
health check did not recognize it as this service", `port_in_use`),
or the Web UI log shows `Address already in use` and `Port 8080 is in use by another program`. The browser cannot open
`http://127.0.0.1:8080`.

**Cause**: Port `8080` (`web_ui.port`) is taken, or another program answers
`GET /api/health` with HTTP 200 but not `{"status": "ok"}`. A development server often
does this. The log names what answered. The first two failures in a row tell the AI
to call again. From the third failure in a row, the agent reports the failure and
stops spinning. After you fix the port, call `interactive_feedback` again.

A Web UI of another version on the port is not a failure. If it is older than the MCP server, runs
on this computer (`network_security.bind_interface` is a loopback address, `0.0.0.0` or `::`) and
holds no task (none waiting, none shown, none answered a moment ago), the MCP server stops it and
starts one of its own release. The log says so: `…停掉它，换成当前版本` ("stop it and switch to the
current version"). A Web UI that you started by hand counts too. Each MCP process does this at most
once per port. Set `web_ui.replace_older_web_ui = false` to turn this off. Every other Web UI of
another version is reused, and the MCP server logs one `WARNING` (new features may be missing): a
newer one, one that does not say its version, one on another computer or on one LAN address, one
that has a task (the `WARNING` says that it is replaced as soon as it is idle), one that refuses to
stop, and any older one while `web_ui.replace_older_web_ui` is `false`. To switch by hand, stop the
old Web UI process or change `web_ui.port`.

**How long the Web UI stays up**: The Web UI that the MCP server starts stays up while at
least one MCP process uses it. Each MCP process renews a lease on it every 10 seconds and
gives the lease back when it exits. When the last MCP process exits, the Web UI exits with it.
A lease that nobody renews ends after 30 seconds, and the Web UI exits 10 seconds after the
last lease has ended: after `kill -9` on the last MCP process it is gone in about 40 seconds.
On macOS and Linux, closing one IDE window does not stop a Web UI that another window uses.
A Web UI that you start by hand never exits by itself, and neither does one from a release
that has no leases: stop those yourself. An MCP process of a release that has no leases
renews nothing, so a Web UI that only such a process still uses can exit when the last
newer process ends. After an upgrade, reload every IDE window.

**Symptom** (`process_exited`): `Web 服务进程启动后退出了（退出码 N），没有开始监听端口 8080。原因写在它的日志里：…/logs/web_ui.log`
("the Web service process exited after it started (exit code N) and did not listen on port 8080;
the reason is in its log").
Read `web_ui.log`. If the process is slow to start but does not exit, the start still fails
after 15 seconds with `Web 服务启动超时 (15秒)` ("Web service start timed out (15 seconds)").

**Fix**:

```bash
# A: temporary (restart IDE after)
export AI_INTERVENTION_AGENT_WEB_UI_PORT=8181

# B: permanent:
ai-intervention-agent --print-config      # config_file_path in JSON
# Then edit config.toml:
#   [web_ui]
#   port = 8181

# C: free the port
pkill -f ai-intervention-agent || true   # stops the MCP processes; their Web UI exits by itself
lsof -nP -iTCP:8080 -sTCP:LISTEN         # a process that still listens after a minute: stop it by hand
```

Update `ai-intervention-agent.serverUrl` when you change the port (for example
`http://localhost:8181`). Env overrides: [`configuration.md`](configuration.md#environment-variable-overrides).

## 2. VS Code panel is blank / shows "Loading..." forever

**Symptom**: The activity bar panel is empty or spins.

**Cause and fix**:

- **`serverUrl` is wrong**: Set it to the real Web UI URL. If the browser cannot open that URL either, see §1.
- **The Web UI is not started yet**: The MCP server starts the Web UI at the first
  `interactive_feedback` call. Ask the AI to call it once. The panel reconnects its event stream
  at most every 5 seconds and reads tasks on connect, so it renders within about 5 seconds after
  the Web UI is up.
- **The panel script is not ready**: Open the Output panel and choose "AI Intervention Agent".
  A healthy start logs `event=webview.ready`. If the panel is visible for 2.5 seconds without it,
  the log has `event=webview.ready_timeout` at level `WARN`. Run
  **Developer: Open Webview Developer Tools** to see CSP and load errors.
- **The server listens on loopback only**: `serverUrl` can point at a LAN IP only after you set
  `network_security.bind_interface` to something other than `127.0.0.1` (the default).
  Then the Web UI asks every client that is not on this computer for a token, and the panel
  cannot send one. Use an address of this computer in `serverUrl` (§24).

## 3. No question shows up after the AI calls `interactive_feedback`

**Symptom**: The AI waits, but the Web UI shows no question.

**Fix**:

1. Refresh the page once. It may have missed an SSE event during a short network break. Since v1.5,
   the server replays the missed events by [`Last-Event-ID`][sse].
2. Run `curl http://127.0.0.1:8080/api/tasks`. If the task is in the list, hard-reload the browser.
3. Read the MCP log. If the port is taken, or a foreign program answers `/api/health`, see §1.
   If a Web UI of another version keeps the port, stop it or change the port.

[sse]: https://html.spec.whatwg.org/multipage/server-sent-events.html#concept-event-stream-last-event-id

## 4. No notifications arrive (Web / sound / system / Bark)

| Channel            | Cause                                                                 | Fix |
| ------------------ | --------------------------------------------------------------------- | --- |
| **Web**            | Tab in background or permission blocked                                 | With **Ask for browser permission automatically** on (default), allow it on the first click. Or open Settings → Notifications and press **Test notification**. Open **Notification check**: if **Notification permission** reads `Blocked. Allow this site in the browser settings`, allow the site in the browser. Safari: System Settings → Notifications → Safari. |
| **Sound**          | `notification.sound_mute = true` or volume 0                        | Settings → Notifications → **Sound and vibration**: turn **Mute** off and raise **Volume**. A browser keeps the sound locked until you click, press a key or tap on the page. On iOS, tap again after another app has used the audio. |
| **System**         | `system_enabled = false` (default)                                  | Set `system_enabled = true`. The channel uses the notification service of the operating system (on Linux a service on the D-Bus session bus, on Windows Toast, on macOS the notification center). When the system refuses a notification, the log has the `ERROR` line `system notification failed; the channel is off`, and the channel stays off until the next start. On macOS, the agent sends the banner as **Terminal**. If you have not yet decided whether Terminal may send notifications, the first banner that anything sends as Terminal on your Mac makes macOS ask once. On macOS 27.2.1 that first banner did not appear on the screen; macOS filed it in the history of the notification center. If no banner comes, allow Terminal in System Settings → Notifications → Terminal; the banners after it appear. macOS does not tell the agent when it turns a banner down, so such a banner is not logged as a failure. The VS Code extension shows its own macOS banners through `macos_native_enabled = true`. |
| **Bark**           | Bad key, unreachable server, loopback (`localhost` / `127.x.x.x` / `::1`, or `0.0.0.0` / `::`) | `curl -v "$BARK_URL/$DEVICE_KEY/test"`. Set `bark_action = "url"` and `bark_url_template = "{base_url}/?task_id={task_id}"`. Copy the LAN suggestion into `web_ui.external_base_url`. See [`configuration.md`](configuration.md). |

Bark goes straight to `bark_url`. It does not read `HTTP_PROXY`, `HTTPS_PROXY`, or `ALL_PROXY`. If `curl -v "$BARK_URL/$DEVICE_KEY/test"` works in a shell that has proxy variables set but the push never arrives, the push is not using the proxy. On a proxy-only network, route below the app (VPN / TUN) or point `bark_url` at a reachable server.

## 5. mDNS (`ai.local`) does not resolve on the LAN

**Symptom**: `http://ai.local:8080` fails on the phone, but `http://<laptop-IP>:8080` works.

**Cause**: mDNS publishes only when `network_security.bind_interface` is your LAN IP
or `0.0.0.0`, not `127.0.0.1` (`bind_interface` is under `[network_security]`; `web_ui.host` does not choose the listen address). After a Wi‑Fi switch, a cable plugged in or out, a new IP address or a wake from sleep, the agent publishes the record again by itself within about 10 seconds (`mdns.auto_refresh`, on by default): wait that long, then try again. While the computer has no usable LAN address (Wi‑Fi off, no DHCP answer yet, or only VPN and virtual machine cards), the agent publishes nothing and keeps waiting for one. It never publishes the address of a tunnel (the TUN of Surge, for example), because no phone can reach it. Multicast-filtered Wi‑Fi (client isolation on a guest or hotel network, for example) still drops it. Open the page by its IP address instead. With `bind_interface` set to `"0.0.0.0"`, every address of the computer works, also one that a new network just gave it, because the Web UI reads the addresses of the network cards for each request. With your LAN IP in `bind_interface`, only that address works. A phone is not this computer, so the page asks it once for `network_security.api_token`.

## 6. “Open the config file in an editor” does nothing or opens the wrong app

**Symptom**: **Open the config file in an editor** is greyed out, shows an error, or opens the wrong app.

**Cause**: `/api/system/open-config-file` follows three rules:

1. The caller must be the computer that runs the service, or send `network_security.api_token`.
   A remote page without the token shows
   `For safety, you can open the file in an editor only on the computer that runs the service.`
2. The file must be the active config or `config.toml.default`.
3. The editor is the first one that is found, in this order: the request `editor` (the settings page
   sends none) → `AI_INTERVENTION_AGENT_OPEN_WITH` → the first on `PATH` among `cursor` / `code` /
   `code-insiders` / `windsurf` / `zed` / `subl` / `mate` / `webstorm` / `pycharm` / `idea` → the
   system opener. If none is found, the page shows
   `No supported editor found (Cursor, VS Code, Sublime and others). Install one and add its command line tool to PATH.`

**Fix**:

```bash
which cursor code
export AI_INTERVENTION_AGENT_OPEN_WITH=cursor
# restart MCP server
```

## 7. PWA "Install" / "Add to Home Screen" prompt does not appear

**Symptom**: Chrome, Edge or Safari does not offer to install the page.

**Cause**: A browser offers to install a page only over HTTPS or on `localhost`. A plain `http://192.168.x.y:8080` address does not qualify.

**Fix**:

1. Run `curl http://127.0.0.1:8080/manifest.webmanifest`. The output must contain `start_url`, `icons` and `"display": "standalone"`.
2. On iOS, tap Share, then Add to Home Screen.
3. If the icon is old, delete the shortcut and add it again. To see the icon that the page offers, run `curl -s http://127.0.0.1:8080/ | grep -A2 apple-touch-icon`.

## 8. Tapping a Bark push opens the Bark app, not this page

**Symptom**: the push arrives, but a tap opens Bark and not this page.

**Cause**: the push has no link (a loopback address is removed), or **When you tap the push** is set to **Do nothing** (`bark_action = "none"`, the default). Only **Open a link** (`bark_action = "url"`) opens a page.

**Fix**:

1. Open Settings → Notifications → Bark push (iPhone) → **More options** → **Server and tap**.
   The line **Can your phone open this page?** shows one of these messages:
   - `Your phone can open this page from the push (<url>).`
   - `The link in the push points to this computer (<url>)…`
   - `No address that your phone can reach was found…`
   - `Put the address below in web_ui.external_base_url…`
   - `No usable LAN address was found…`
2. Press **Copy LAN address**, paste it into `web_ui.external_base_url`, save, and try again.
3. Optional: `curl http://127.0.0.1:<port>/api/system/network-base-url-status`
   (`recommendation`: `ok` / `configure_external_base_url` / `bind_lan_interface`).

`0.0.0.0` is not a valid `external_base_url` (bind wildcard, not reachable from a phone).

## 9. A check fails locally but passes in GitHub Actions (or vice versa)

**Symptom**: `cargo test --workspace`, `cargo clippy` or another check gives a different result from CI.

**Cause and fix**:

- Your Rust toolchain differs from CI. `rust-toolchain.toml` pins one version (1.100.1) with the `wasm32-unknown-unknown` target. `rust-version` in `Cargo.toml` is the oldest Rust that the code accepts (1.90). Run `rustup toolchain install` in the repository to get the pinned version. A newer release adds lints, so moving the pin is a change of its own: run clippy and the tests with the new version first.
- Your dependencies differ from the lock file. Add `--locked` to the `cargo` command, so that it uses `Cargo.lock` as it is. For the Python tools, run `make install` (`uv sync --frozen --all-groups`). CI also uses `--frozen`.
- Your Node version differs from CI. CI uses v24. Run `fnm exec --using v24.14.0 -- npm run vscode:check`.

If none of these is the cause, open a [bug report][bug] and add `[ci]` to the title.

[bug]: https://github.com/xiadengma/ai-intervention-agent/issues/new?template=bug_report.yml

## 10. `Dependency Review` GitHub check fails with "not supported on this repository"

**Symptom**: The log contains `Dependency review is not supported on this repository.`

**Cause**: The repository has the Dependency graph turned off. This is common on forks. A private repository also needs GitHub Advanced Security.

**Fix** (owner): Open Settings → Code security, turn on **Dependency graph**, and re-run the job. The log line also links to the `settings/security_analysis` page of the repository. To check the setting, run `gh api repos/<owner>/<repo>/dependency-graph/sbom --silent`. The command exits with 0 when the graph is on, and fails with HTTP 404 when it is off. The red check comes from the repository setting. It does not show a problem in the dependencies of the PR.

## 11. Cursor shows "Extension host terminated unexpectedly 3 times within the last 5 minutes"

**Symptom**: The banner appears during normal use, or while `interactive_feedback` waits.

**Cause**: This is a [known Cursor issue][cursor-ext-host] and often has nothing to do with this extension. If the MCP panel stays green, another extension is the likely cause. `interactive_feedback` ignores a `timeout` or `timeout_seconds` argument from the caller.

**Fix**: Run **Developer: Restart Extension Host**, and update Cursor. If the MCP log shows `a callback panicked` on an `ERROR` line, open an [issue][bug]. If the banner appears only while a question waits, keep the Web UI or the panel in the foreground and reply before `frontend_countdown` ends. For `extensionHost crashed with code 9`, see §14.

[cursor-ext-host]: https://forum.cursor.com/t/how-to-recover-from-extension-host-terminated-unexpectedly-3-times/148772

## 12. Open VSX publish step fails (`displayName` mismatch / pinned `ovsx` upgrade)

**Symptom**: The Open VSX job fails, for example with `Display name in extension.vsixmanifest and package.json does not match.`

**Cause**: `ovsx publish` compares the unresolved NLS placeholders in `package.json` with the VSIX manifest. The repository already writes `displayName` as a literal, so the error returns only if someone changes it back to `%displayName%`. `release.yml` also pins the `ovsx` version on two lines, and both lines must match.

**Fix**: Write `displayName` as a literal again:

```diff
- "displayName": "%displayName%",
+ "displayName": "AI Intervention Agent",
```

`release.yml` pins `ovsx` like this:

```yaml
npx --yes ovsx@0.10.9 verify-pat xiadengma -p "$OVSX_TOKEN"
npx --yes ovsx@0.10.9 publish -p "$OVSX_TOKEN" vsix/*.vsix
```

To upgrade `ovsx`, run `npm run vscode:package`, check the new version with `ovsx@<new> verify-pat`, change both YAML lines together, and never use `ovsx@latest` in CI. See [`CHANGELOG.md`](../CHANGELOG.md) and [`release-recovery.md`](release-recovery.md).

## 13. Backend `/api/system/*` JSON fields look empty in scripts

> The in-app dashboards that consumed these endpoints were removed. CI, Prometheus, probes,
> and `curl` still depend on the field names.

**Symptom**: `curl /api/system/recent-logs | jq '.logs'` prints `null` (the list is under `.entries`); `curl /api/system/health | jq '.checks.notification.status'` prints `null` (the notification check answers with `ok`, not `status`).

**Cause**: HTTP 200 returns JSON, but the script reads the wrong key.

**Fix**: Run `curl -s http://localhost:8080/api/system/<endpoint> | jq`, and compare the top-level keys with the keys that your script reads. Test the key names in your own code. See [`observability/README.md`](observability/README.md).

## 14. The log says `extensionHost crashed with code 9 and reason 'killed'`

**Symptom**: The host restarts with code 9. This extension logged no error before.

**Cause**: The OS sent `SIGKILL` (jetsam or port exhaustion; see [VS Code issue 326338][vscode-326338]), or someone ran `kill -9`.

**Fix** (macOS):

```bash
/usr/bin/log show --last 30m \
  --predicate 'eventMessage CONTAINS "FATAL exception" OR eventMessage CONTAINS "exiting with signal 9"' \
  | grep -iE "code helper|cursor helper"
ls -lt /Library/Logs/DiagnosticReports/JetsamEvent-*.ips | head
```

Then retry with `cursor --disable-extensions`. Open the Output panel and choose the **AI Intervention Agent** channel. A line with `sse.buffer_overflow` comes from the intentional 1 MiB limit of the event stream. It is not a host kill. If the crash still happens, open an [issue][bug] and attach the Jetsam lines.

[vscode-326338]: https://github.com/microsoft/vscode/issues/326338

## 15. The sidebar panel is slow to appear or to reload

**Symptom**: a long loading skeleton, or a slow render of a prompt with long code blocks.

**Cause**: these numbers are medians of warm runs on an Apple-silicon Mac.

- The editor creates a cold webview: about 1 s in Cursor. Nothing in the extension can shorten it.
- From setting the HTML to content on screen, the extension needs about 60 ms in VS Code and about
  90 ms in Cursor.
- Re-showing the sidebar takes about 55 ms, or about 25 ms with
  `ai-intervention-agent.webview.retainContextWhenHidden` (more memory; off by default).
- A prompt with long code blocks needs more time on its first render, because the webview colors
  the code.

**Fix**:

1. Open **Output → AI Intervention Agent** and compare the `event=webview.ready` time with the moment
   you opened the panel. A gap there is the editor creating the webview, not the extension.
2. Run **Developer: Open Webview Developer Tools** and look in the console for Content Security Policy
   errors.
3. For numbers, start the editor with the probe on, hide and show the sidebar a few times, then
   summarize the file from a checkout of this repository:

   ```bash
   AIIA_WEBVIEW_BENCH_OUTPUT=/tmp/aiia-webview.ndjson cursor .
   npm run vscode:webview-bench -- --input /tmp/aiia-webview.ndjson
   ```

4. If only long prompts are slow, time the request that the panel makes for the active task:
   `curl -s -o /dev/null -w '%{time_total}\n' http://localhost:8080/api/config`.

## 16. Cursor marks the server "Needs Authentication" or lists an `mcp_auth` tool

**Symptom**: The server shows **Needs Authentication**, or the tool list has an extra `mcp_auth` tool.

**Cause**: This server uses stdio (`ai-intervention-agent`). Cursor adds `mcp_auth` and marks the server as needing authentication when any error text contains `unauthorized` or `401`. For example, another program on the Web UI port can return such an error.

**Fix**: Search the MCP log (or `~/Library/Application Support/Cursor/logs/.../mcp-server-user-*.log`) for `401` and `unauthorized`. If you find one, see §1. Then run **Developer: Reload Window**. A plain `403 Forbidden` page from the Web UI itself (the Web UI log says `refused access from <address>`) is a different problem. For that one, check `network_security.allowed_networks` and `blocked_ips`.

## 17. A local image in the prompt is replaced by an "image not shown" note, or shows as broken

**Symptom**: `![shot](path)` becomes a note or broken icon.

**Cause**: the MCP server inlines the images that it allows. When it skips one, the note gives the
reason, for example `outside the allowed folders`, `file not found`, or a size or count limit. The limits
are in [`configuration.md`](configuration.md).

A broken icon without a note has another cause:

- The image is a remote `https:` address. The content security policy of the page blocks it.
- `local_image_dirs = []` turns the feature off.
- The Web UI restarted. It keeps images in memory only.

**Fix**:

1. Set the log level to `DEBUG` (see the top of this page), send the prompt again, and search the MCP
   log for `本地图片` ("local images"). An `INFO` line counts the images sent and skipped. A `DEBUG`
   line for each skipped image gives the reason.
2. Check the status code that the Web UI returns for the first image of the task:
   `curl -s -o /dev/null -w '%{http_code}\n' http://localhost:8080/api/tasks/<task_id>/images/0`
3. If the client sends no workspace folders, set `local_image_dirs = ["auto", "~/work"]`.

## 18. Every start of the MCP server logs a `WARNING` line, `event=server.boot`

**Symptom**: Each start logs `event=server.boot version=… transport=stdio …` at level `WARNING`.

**Cause**: This is an intentional banner. The default log level is `WARNING`, so the line shows. Include it in bug reports. To hide it, set `web_ui.log_level = "ERROR"` and restart the MCP server. The server reads the level only at start.

## 19. A button in the Web UI does nothing, and the browser shows `403 cross_origin_write_blocked`

**Symptom**: Writes fail with `cross_origin_write_blocked`. Behind a reverse proxy or on a custom host, the Web UI log has `refused a cross-origin write: <method> <path> (Origin=…, Host=…, Sec-Fetch-Site=…)`.

**Cause**: A request that changes state must come from the origin of the Web UI itself, or from an allowed origin. A plain HTTP nginx that rewrites `Host` breaks this match. The full rules are in [`configuration.md`](configuration.md).

**Fix**:

1. Set `web_ui.external_base_url` to the URL that you type in the browser, and restart the MCP server.
2. In nginx, set `proxy_set_header Host $http_host;` and add the host name to `network_security.trusted_hosts`.

See also [`deployment.md`](deployment.md).

## 20. A call ends with `MCP error -32001: Request timed out` after about two minutes

**Symptom**: The call fails after about 120 seconds (Cursor IDE) or about 60 seconds (CLI agent). The question may still be on the page.

**Cause**: The client has an idle timeout. If the client sends a progress token with the call, the server sends a progress message every 20 seconds (`Waiting for human feedback (N s)`). Releases before 1.9.0 send no progress messages. A CLI agent ignores progress and always stops after 60 seconds. It also ignores the `timeout` field of the server entry in `mcp.json` (checked with the agent runtime of Cursor SDK 1.5.2 and `timeout: 600`: the call ended after 60 seconds). [`configuration.md`](configuration.md#feedback) explains the lower limit of the backend wait and `frontend_countdown`.

**Fix**: Answer sooner, lower `frontend_countdown` while the panel is open, or raise the client timeout if the client allows it. The log line `等待任务完成:` ("waiting for the task to finish:") shows the limit of the server (`超时: 280秒`, "timeout: 280 seconds", with the default countdown of 240 seconds). If the call fails at 120 seconds and the server limit is higher, the client timeout caused the failure.

## 21. The Web UI page stops answering while a question is waiting

**Symptom**: The browser shows `ERR_CONNECTION_REFUSED` and then recovers. The log has a line such as
`Web UI 没有响应（连续 3 次连接被拒绝），任务 <task_id> 仍在等待，正在重新启动（第 1/3 次）`
("the Web UI did not respond (3 refused connections in a row); task <task_id> is still waiting;
restarting, attempt 1 of 3").

**Cause**: The Web UI exited while a task waited. Windows that share one `web_ui.port`, a `kill`, or a crash can do this. The server restarts the Web UI up to three times and restores the tasks from `tasks-<port>.json` next to `config.toml`. If a restart fails, the log has `重新启动 Web UI 失败` ("failed to restart the Web UI"). §1 covers the usual causes.

**Fix**: Usually, wait and reload the page. If the page does not recover, run `lsof -nP -iTCP:8080 -sTCP:LISTEN` (use your `web_ui.port`) to see which process listens on the port.

## 22. A long message shows as plain text

**Symptom**: The question shows as raw text in a monospace block, with the Markdown marks still in it. This happens on the Web UI page and in the VS Code panel.

**Cause**: Both draw the Markdown in the browser, and drawing is very slow on some long inputs. A message with more than 200,000 characters is shown as plain text, in one block. The server sends the text as it is and takes no part in this.

The panel draws the Markdown with `marked`, and it shows plain text in two more cases. `marked` may not be loaded yet: the panel loads it at start, waits 5 seconds at most, and draws the message again as Markdown when `marked` is ready. Or `marked` may have raised an error.

**Fix**: Send a shorter message, or split it into two. The plain text is complete, so you can read all of it. In VS Code, set `ai-intervention-agent.logLevel` to `debug`. The Output panel then has the line `message has N characters, rendering as plain text` each time this happens (N is the length, never the text).

## 23. The log says `加载配置文件失败`, and the program runs with the default settings

**Symptom**: The log has an `ERROR` line `加载配置文件失败: <path>: <reason>` ("failed to load the config file"), then a `WARNING` line `先用默认配置运行，不会改写这个配置文件` ("running with the defaults for now; the file is not rewritten"). Your settings do not apply. At start there is a second `ERROR` line, `读取 network_security 配置失败` ("failed to read network_security"). It says that the program listens only on `127.0.0.1` and lets only this machine in.

**Cause**: The content of the file has a mistake: a TOML syntax error (the reason names the line and the column), a key that appears twice, or text that is not UTF-8. The program never rewrites such a file, so your text stays as you wrote it.

**Fix**: Open the file that the line names. Correct the line that the reason names, and save. The running process reloads the file within a few seconds. The listen address changes only after you restart the MCP server. To start again from the defaults, delete the file. The program writes a new one at the next start.

## 24. The Web UI shows a sign-in page or answers `401`

**Symptom**: A phone or another computer gets a page that asks for a token. A script gets `401` with the error `token_required`, `invalid_token` or `token_not_configured`, or `429` with `Retry-After` after ten wrong tokens. The browser on the computer that runs the Web UI still works, also at `http://ai.local:8080` and at the LAN address of that computer (when the Web UI listens on `0.0.0.0`). The VS Code panel stays empty when `serverUrl` is a LAN address. `interactive_feedback` stops after three failures in a row, and its reason starts with `Web UI 拒绝了新任务（HTTP 401` ("the Web UI refused the new task"). The Web UI log has `refused <address>: the API token is not right (<method> <path>)` for each wrong token (`refused the sign-in of <address>: the API token is not right` for the sign-in page). When no token is set, the start also logs `the Web UI listens on 0.0.0.0, which is more than this computer, but network_security.api_token is not set`.

**Cause**: The Web UI listens beyond this computer (`network_security.bind_interface` is `0.0.0.0` or a LAN address). A client that is not on this computer must show `network_security.api_token`. This is the [token wall](configuration.md#token-wall).

**Fix**:

1. `token_not_configured`: no token is set. For a Web UI on `0.0.0.0`, run `curl -X POST http://127.0.0.1:8080/api/system/rotate-api-token` on the computer that runs it (use your `web_ui.port`). A Web UI on one LAN address does not answer there: write `api_token` (16 characters or more) under `[network_security]` in `config.toml` instead. The Web UI and the MCP server on this computer apply it within about 2 seconds.
2. `token_required` or `invalid_token`: paste the value of `api_token` on the sign-in page, or open `http://<address>:8080/#token=<token>` once. A script sends `Authorization: Bearer <token>` or `X-API-Token: <token>`.
3. `429`: wait the seconds in `Retry-After`. The wait is per address and ends 60 seconds after the oldest of the ten wrong tokens.
4. A browser that asks you to sign in again and again: check that it keeps cookies for the address. A new `api_token` signs every browser out, also a page that stays open. That page reloads itself to the sign-in page within about 30 seconds. When it holds text or an image of yours, it says that the sign-in has ended and keeps them: copy what you need, reload the page and sign in again.
5. The VS Code panel: it cannot send a token. Set `ai-intervention-agent.serverUrl` to an address of this computer, such as `http://localhost:8080`. For a Web UI on another computer, use an SSH tunnel (`ssh -L 8080:127.0.0.1:8080 <host>`).
6. The Shortcuts web view on an iPhone: it may not keep the cookie. Put the token in the address of the shortcut: `http://ai.local:8080/#token=<token>`.
7. A plain `403 Forbidden` page instead of the sign-in page: the check of `network_security.allowed_networks` and `blocked_ips` comes before the wall, and the address of the client failed it. The default list holds this computer and `192.168.0.0/16`, `10.0.0.0/8` and `172.16.0.0/12`. A phone that connects over a VPN with other addresses (Tailscale uses `100.64.0.0/10`), or over IPv6, needs its range in the list. The Web UI log has `refused access from <address>`, for both lists.

## 25. A code block has no colors

**Symptom**: In the Web UI page or the VS Code panel, a fenced code block shows as plain monospace text, with no colors.

**Cause**: Prism colors code in the browser and in the VS Code webview. There are two causes.

- The block has more than 12,000 characters. The Prism grammars take quadratic time on some input: 20,000 letters in a row keep the JavaScript grammar busy for two seconds, and 100,000 characters of `<a ` keep the HTML grammar busy for twenty. The page and the panel leave a block of more than 12,000 characters without colors, so one block cannot freeze the tab or the panel. The text is complete, and the copy button copies all of it.
- The language is not on the list. The page and the panel color a block whose fence names `js`, `css`, `html`, `bash` (`sh`, `zsh`), `c`, `cpp`, `csharp` (`cs`), `diff` (`patch`), `docker` (`dockerfile`), `go` (`golang`), `ini`, `java`, `json` (`jsonc`), `jsx`, `kotlin` (`kt`), `lua`, `makefile` (`make`), `markdown` (`md`), `nginx`, `php`, `powershell` (`pwsh`, `ps1`), `python` (`py`), `ruby` (`rb`), `rust` (`rs`), `scss`, `shell-session` (`console`), `sql`, `swift`, `toml`, `tsx`, `typescript` (`ts`) or `yaml` (`yml`). They load the file of a language the first time a block needs it. A block in any other language, such as `haskell`, stays plain.

**Fix**: Split a long block into parts of fewer than 12,000 characters, or read it as plain text. For a language on the list, open the browser console and look for a failed request to `/static/js/prism-components/`. In the panel, run `Developer: Open Webview Developer Tools` and look for a failed request to `prism-components/`.

## 26. `cargo xtask build-ui` stops with "the wasm32 target is not installed"

**Symptom**: The build of the page stops at once with `Error: the wasm32 target is not installed. Run `rustup target add wasm32-unknown-unknown``. `rustup target list --installed` lists `wasm32-unknown-unknown`, and `rustup target add wasm32-unknown-unknown` changes nothing.

**Cause**: The `rustc` that the build runs is not the one of the pinned rustup toolchain. Another Rust comes first on `PATH`, for example the `rust` package of Homebrew. That Rust ignores `rust-toolchain.toml` and has no `wasm32` target. The same happens when `~/.cargo/bin` holds rustup proxies that point at a file that no longer exists (for example a missing `rustup-init`): the shell skips a proxy that it cannot run and takes the next `rustc` on `PATH`.

**Fix**: In the clone, run `rustc --print sysroot`. A folder under `~/.rustup/toolchains/1.100.1-…` is right. Any other folder (for example `/opt/homebrew/Cellar/rust/1.100.1`) is the cause. Put the pinned toolchain first on `PATH` for this shell, and run the build again:

```bash
export PATH="$(dirname "$(rustup which rustc)"):$PATH"
export DYLD_FALLBACK_LIBRARY_PATH="$(rustc --print sysroot)/lib"   # macOS only, see below
rustc --print sysroot   # now a folder under ~/.rustup/toolchains/
cargo xtask build-ui
cargo install --locked --path crates/ai-intervention-agent
```

The second `export` is for macOS. A proxy of rustup sets `DYLD_FALLBACK_LIBRARY_PATH` for the programs that it starts, and with the folder of the toolchain on `PATH` you skip the proxy. Without the variable, `rust-objcopy` of the toolchain cannot load `libLLVM.dylib` ([rust-lang/rust#164063](https://github.com/rust-lang/rust/issues/164063)). The build still succeeds, but it prints `warning: stripping debug info with `rust-objcopy` failed: signal: 6 (SIGABRT)` once, for the binary (the note says `Library not loaded: @rpath/libLLVM.dylib`), and the release binary keeps its symbols, so it is 3.1 MB larger. It works the same. Build scripts and proc macros never go through `rust-objcopy`: `Cargo.toml` sets `strip = "none"` in `[profile.dev.build-override]` and `[profile.release.build-override]`, so `cargo test`, `make ci` and a debug build print no such warning with or without the variable. Cargo stores the warning of a build and prints it again on every later build until the unit is built again. If you see it in a clone that you built before, run `cargo clean -p ai-intervention-agent` first, because a new value of the variable does not make cargo build again.

To make it last, repair the proxies (`ls -l ~/.cargo/bin/rustc` must lead to a file that exists), or take the other `rust` package out of the front of `PATH`. When the proxies are broken, `rustup run 1.100.1 cargo xtask build-ui` does not help: the build starts `rustc` by name (the program in `RUSTC`, if you set that variable), and `rustup run` puts `~/.cargo/bin` in front of `PATH`, not the folder of the toolchain.

## Still stuck?

1. [`SUPPORT.md`](../.github/SUPPORT.md)
2. Security: [`SECURITY.md`](../.github/SECURITY.md) (not a public issue)
3. [GitHub Discussion][disc]

[disc]: https://github.com/xiadengma/ai-intervention-agent/discussions
