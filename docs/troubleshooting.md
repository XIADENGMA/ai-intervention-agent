# Troubleshooting

> Chinese: [`troubleshooting.zh-CN.md`](troubleshooting.zh-CN.md)

Symptom → cause → fix for the most common runtime issues. For channels and
escalation, see [`SUPPORT.md`](../.github/SUPPORT.md).

> Set `web_ui.log_level = "DEBUG"` in `config.toml` (or
> `AI_INTERVENTION_AGENT_LOG_LEVEL=DEBUG`, which wins), restart the MCP
> server, or set `ai-intervention-agent.logLevel` to `debug` in VS Code.
> Reproduce once and copy the last 20–30 lines of stderr / Output.

**By area:** Web UI → §1, 3, 5, 7, 8, 19, 21 · VS Code extension → §2, 15 ·
Notifications → §4, 8 · MCP client → §16, 20 · Configuration → §6, 17, 18, 19
(details in [`configuration.md`](configuration.md)) · Install / CI → §9, 10 ·
Release → §12 · Performance → §15 ([`performance.md`](performance.md)) ·
Monitoring payloads → §13 ([`observability/README.md`](observability/README.md)).

## 1. Web UI does not start (port already in use)

**Symptom**: no question appears (the tool returns in seconds); MCP log shows
`端口 127.0.0.1:8080 已被占用（health-check 未识别为本服务）` (`port_in_use`),
or Web UI log shows `Address already in use` / `Errno 48`; browser cannot open
`http://127.0.0.1:8080`.

**Cause**: port `8080` (`web_ui.port`) is taken, or something answers
`GET /api/health` with HTTP 200 but not `{"status": "ok"}` (a dev server is
common). The log names what answered. If the log says the Web UI on the port is
another version than this MCP server, stop the orphan or change the port. Two
failed calls return a re-call prompt; from the third on the agent reports the
failure and stops spinning. After you fix the port, call `interactive_feedback`
again.

**Symptom** (`process_exited`): `Web 服务进程启动后退出了（退出码 N），没有开始监听端口 8080。原因写在它的日志里：…/logs/web_ui.log`.
Read `web_ui.log`. Slow start without exit still ends at
`Web 服务启动超时 (15秒)` after 15 seconds.

**Fix**:

```bash
# A: temporary (restart IDE after)
export AI_INTERVENTION_AGENT_WEB_UI_PORT=8181

# B: permanent:
ai-intervention-agent --print-config      # config_file_path in JSON
uvx ai-intervention-agent --print-config  # same via uvx
# Then edit config.toml:
#   [web_ui]
#   port = 8181

# C: free the port
pkill -f ai-intervention-agent || true
lsof -nP -iTCP:8080 -sTCP:LISTEN
```

Update `ai-intervention-agent.serverUrl` when you change the port (e.g.
`http://localhost:8181`). Env overrides: [`configuration.md`](configuration.md#environment-variable-overrides).

## 2. VS Code panel is blank / shows "Loading..." forever

**Symptom**: the activity bar panel is empty or spins.

**Cause / fix**:

- **`serverUrl` wrong**: match the real Web UI URL; if the browser fails too, see §1.
- **MCP not started**: call any MCP tool once (e.g. `interactive_feedback`).
  The panel reconnects its event stream at most every 5 seconds and reads tasks
  on connect, so it renders within about 5 seconds after the Web UI is up.
- **Script not ready**: Output → "AI Intervention Agent". Healthy: `event=webview.ready`.
  After 2.5 s visible without ready: `event=webview.ready_timeout` at `WARN`.
  Use **Developer: Open Webview Developer Tools** for CSP / load errors.
- **Firewall**: point `serverUrl` at a LAN IP only after
  `network_security.bind_interface` is not `127.0.0.1` (default).

## 3. Task list is empty after the AI calls `interactive_feedback`

**Symptom**: the AI waits but the Web UI shows no task.

**Fix**:

1. Refresh once (missed SSE during a blip; v1.5+ replays with [`Last-Event-ID`][sse]).
2. `curl http://127.0.0.1:8080/api/tasks`: if the task is there, hard-reload the browser.
3. MCP log: port taken or foreign `/api/health` → §1; version mismatch on an orphan Web UI → stop it or change port.

[sse]: https://html.spec.whatwg.org/multipage/server-sent-events.html#concept-event-stream-last-event-id

## 4. No notifications arrive (Web / sound / system / Bark)

| Channel            | Cause                                                                 | Fix |
| ------------------ | --------------------------------------------------------------------- | --- |
| **Web**            | Tab in background or permission denied                                  | With **Auto-request browser notification permission** on (default), allow on first click; or Settings → **Test functions** → **Test desktop notification**. If **Notification permission** reads `Denied. Allow this site in browser settings.`, allow the site. Safari: System Settings → Notifications → Safari. |
| **Sound**          | `notification.sound_mute = true` or volume 0                        | Settings → **Sound notifications** → turn **Mute mode** off, raise **Volume control**. iOS needs the page foreground once per session. |
| **System (plyer)** | `system_enabled = false` (default)                                  | Set `system_enabled = true`. On macOS this channel also needs `pyobjus` (not installed with the package); without it the channel is skipped and the log says so. The VS Code extension shows its own macOS banners through `macos_native_enabled = true`. Linux: `libnotify`; Windows: Toast. |
| **Bark**           | Bad key, unreachable server, loopback (`localhost` / `127.x.x.x` / `::1`, or `0.0.0.0` / `::`) | `curl -v "$BARK_URL/$DEVICE_KEY/test"`. Set `bark_action = "url"` and `bark_url_template = "{base_url}/?task_id={task_id}"`. Copy the LAN suggestion into `web_ui.external_base_url`. See [`configuration.md`](configuration.md). |

Bark goes straight to `bark_url`. It does not read `HTTP_PROXY`, `HTTPS_PROXY`, or `ALL_PROXY`. If `curl -v "$BARK_URL/$DEVICE_KEY/test"` works in a shell that has proxy variables set but the push never arrives, the push is not using the proxy. On a proxy-only network, route below the app (VPN / TUN) or point `bark_url` at a reachable server.

## 5. mDNS (`ai.local`) does not resolve on the LAN

**Symptom**: `http://ai.local:8080` fails on the phone; `http://<laptop-IP>:8080` works.

**Cause**: mDNS publishes only when `network_security.bind_interface` is your LAN IP
or `0.0.0.0`, not `127.0.0.1` (`bind_interface` is under `[network_security]`; `web_ui.host` does not choose the listen address). Sleep or multicast-filtered Wi‑Fi can drop the record; use IP or QR from settings when `bind_interface = "0.0.0.0"`.

## 6. `Open in IDE` button does nothing / opens the wrong editor

**Symptom**: **Open config file in IDE** is greyed out, errors, or opens the wrong app.

**Cause**: `/api/system/open-config-file` allows (1) local host or
`network_security.api_token` (a remote UI without it shows
`Open-in-IDE is only available on the local machine running the server.`); (2)
only the active config and `config.toml.default`; (3) editor:
request `editor` (settings page sends none) → `AI_INTERVENTION_AGENT_OPEN_WITH` →
first on `PATH` among `cursor` / `code` / `code-insiders` / `windsurf` / `zed` /
`subl` / `mate` / `webstorm` / `pycharm` / `idea` → system opener; else
`No supported IDE (Cursor / VS Code / Sublime / etc.) found in PATH.`

**Fix**:

```bash
which cursor code
export AI_INTERVENTION_AGENT_OPEN_WITH=cursor
# restart MCP server
```

## 7. PWA "Install" / "Add to Home Screen" prompt does not appear

**Symptom**: Chrome / Edge / Safari does not offer install.

**Cause**: install needs HTTPS or `localhost`; plain `http://192.168.x.y:8080` will not.
Check `curl http://127.0.0.1:8080/manifest.webmanifest` for `start_url`, `icons`,
`display: standalone`. iOS: Share → Add to Home Screen. Stale icon: delete the shortcut and re-add; verify with `curl -s http://127.0.0.1:8080/ | grep -A2 apple-touch-icon`.

## 8. Tapping a Bark notification opens the Bark app instead of the PWA

**Symptom**: push arrives; tap opens Bark, not the feedback page.

**Cause**: no `url` in the payload (loopback stripped), or `bark_action = "none"` (default; only `bark_action = "url"` deep-links).

**Fix**:

1. Settings → Notifications → Bark. Status lines on screen include:

`Current base_url: <url> (Bark notifications open correctly on mobile…)`

`Current base_url is a loopback address (<url>)…`

`No externally reachable base_url detected…`

`Suggested fix: copy the LAN address below…`

`No usable LAN interface detected…`

Use **Copy LAN URL**, paste into `web_ui.external_base_url`, save, retry.
2. Optional: `curl http://127.0.0.1:<port>/api/system/network-base-url-status`
   (`recommendation`: `ok` / `configure_external_base_url` / `bind_lan_interface`).

`0.0.0.0` is not a valid `external_base_url` (bind wildcard, not reachable from a phone).

## 9. CI Gate fails locally but passes in GitHub Actions (or vice versa)

**Symptom**: `uv run python scripts/ci_gate.py` disagrees with CI.

**Cause / fix**:

- `uv sync --all-groups` if lock drift (`--frozen` in CI).
- Node: CI uses v24. Run `fnm exec --using v24.14.0 -- npm run vscode:check`.
- Timezone: `TZ=UTC uv run pytest tests/test_i18n_relative_time_thresholds.py`.

Otherwise, open a [bug report][bug] with prefix `[ci]`.

[bug]: https://github.com/xiadengma/ai-intervention-agent/issues/new?template=bug_report.yml

## 10. `Dependency Review` GitHub check fails with "not supported on this repository"

**Symptom**: log contains `Dependency review is not supported on this repository`.

**Cause**: Dependency graph is off (common on private repos and forks).

**Fix** (owner): Settings → Code security → enable **Dependency graph**; re-run the job.
Verify: `gh api repos/<owner>/<repo>/vulnerability-alerts -i` (204 = on). Red here is
infrastructure only, not a dependency flaw in the PR.

## 11. Cursor shows "Extension host terminated unexpectedly 3 times within the last 5 minutes"

**Symptom**: banner during normal use or while `interactive_feedback` blocks.

**Cause**: [known Cursor issue][cursor-ext-host]; often not this extension. MCP panel
stays green → another extension. `interactive_feedback` ignores caller `timeout` /
`timeout_seconds`.

**Fix**: **Developer: Restart Extension Host**; update Cursor; if the DEBUG MCP log shows an unexpected
`处理通知事件失败`, open an [issue][bug]. If it only happens while waiting, keep the Web UI /
panel focused and reply inside `frontend_countdown`. `extensionHost crashed with code 9` → §14.

[cursor-ext-host]: https://forum.cursor.com/t/how-to-recover-from-extension-host-terminated-unexpectedly-3-times/148772

## 12. Open VSX publish step fails (`displayName` mismatch / pinned `ovsx` upgrade)

**Symptom**: Open VSX job errors, e.g. `Display name in extension.vsixmanifest and package.json does not match.`

**Cause**: `ovsx publish` compares unresolved NLS placeholders in `package.json` to the VSIX manifest. The repository already pins `displayName` as a literal, so the error comes back only if someone turns it into `%displayName%` again. Pin the CLI version in `release.yml` (both lines must match).

**Fix**:

```diff
- "displayName": "%displayName%",
+ "displayName": "AI Intervention Agent",
```

```yaml
npx --yes ovsx@0.10.9 verify-pat xiadengma -p "$OVSX_TOKEN"
npx --yes ovsx@0.10.9 publish -p "$OVSX_TOKEN" vsix/*.vsix
```

Upgrade: `npm run vscode:package`, dry-run `ovsx@<new>` with `verify-pat`, bump both
YAML lines together, never `ovsx@latest` in CI. See [`CHANGELOG.md`](../CHANGELOG.md) and
[`release-recovery.md`](release-recovery.md).

## 13. Backend `/api/system/*` JSON fields look empty in scripts

> The in-app dashboards that consumed these endpoints were removed. CI, Prometheus, probes,
> and `curl` still depend on the field names.

**Symptom**: `curl /api/system/recent-logs | jq '.logs'` prints `null` (the list is under `.entries`); `curl /api/system/health | jq '.checks.notification.status'` prints `null` (the notification check answers with `ok`, not `status`).

**Cause**: consumer reads the wrong key while HTTP 200 returns JSON.

**Fix**: `curl -s http://localhost:8080/api/system/<endpoint> | jq` and match top-level keys
to your consumer. Pin keys in your own tests. See [`observability/README.md`](observability/README.md).

## 14. The log says `extensionHost crashed with code 9 and reason 'killed'`

**Symptom**: host restarts with code 9; no prior error from this extension.

**Cause**: `SIGKILL` from the OS (jetsam, port exhaustion; see [VS Code class][vscode-326338]) or `kill -9`.

**Fix** (macOS):

```bash
/usr/bin/log show --last 30m \
  --predicate 'eventMessage CONTAINS "FATAL exception" OR eventMessage CONTAINS "exiting with signal 9"' \
  | grep -iE "code helper|cursor helper"
ls -lt /Library/Logs/DiagnosticReports/JetsamEvent-*.ips | head
```

Retry with `cursor --disable-extensions`. Output → AI Intervention Agent: `sse.buffer_overflow`
is an intentional 1 MiB SSE limit, not a host kill. Still stuck → [issue][bug] with Jetsam lines.

[vscode-326338]: https://github.com/microsoft/vscode/issues/326338

## 15. The sidebar panel is slow to appear or to reload

**Symptom**: long loading skeleton or slow long prompts.

**Cause**: cold webview creation (~1 s in Cursor) is editor-side; extension HTML-to-ready is
~60–90 ms; re-show ~55 ms (or ~25 ms with `ai-intervention-agent.webview.retainContextWhenHidden`).
Long code blocks: server highlight dominates first hit. Details and benchmarks:
[`performance.md`](performance.md).

**Fix**: compare `event=webview.ready` timing in Output; webview devtools for CSP noise;
optional `AIIA_WEBVIEW_BENCH_OUTPUT=/tmp/aiia-webview.ndjson` + `npm run vscode:webview-bench`.
Time markdown: `curl -s -o /dev/null -w '%{time_total}\n' http://localhost:8080/api/config`.

## 16. Cursor marks the server "Needs Authentication" or lists an `mcp_auth` tool

**Symptom**: **Needs Authentication** or extra `mcp_auth` in the tool list.

**Cause**: this server uses stdio (`uvx ai-intervention-agent`); Cursor injects `mcp_auth` and
marks auth needed when any error text contains `unauthorized` or `401` (e.g. another program on the Web UI port).

**Fix**: MCP Logs (or `~/Library/Application Support/Cursor/logs/.../mcp-server-user-*.log`) for
`401` / `unauthorized` → §1; **Developer: Reload Window**. Web UI "access denied" is separate:
check `network_security.allowed_networks` and `blocked_ips`.

## 17. A local image in the prompt is replaced by an "image not shown" note, or shows as broken

**Symptom**: `![shot](path)` becomes a note or broken icon.

**Cause**: MCP inlines allowed images; notes cite `outside the allowed folders`, `file not found`,
size/count limits, etc. Broken without a note: remote `https:` / `data:` (CSP), `local_image_dirs = []`,
or Web UI restart (images are in-memory). Limits: [`configuration.md`](configuration.md).

**Fix**: MCP log `本地图片`; `curl -s -o /dev/null -w '%{http_code}\n' http://localhost:8080/api/tasks/<task_id>/images/0`;
set `local_image_dirs = ["auto", "~/work"]` when the client sends no workspace folders.

## 18. Every start of the MCP server logs a `WARNING` line, `event=server.boot`

**Symptom**: `event=server.boot version=… transport=stdio …` at `WARNING`.

**Cause**: intentional banner at default log level `WARNING`. Include it in bug reports.
`web_ui.log_level = "ERROR"` hides it after you restart the MCP server (the level is read at start).

## 19. A button in the Web UI does nothing, and the browser shows `403 cross_origin_write_blocked`

**Symptom**: writes fail with `cross_origin_write_blocked`; log `拒绝跨源写请求` with `Origin` / `Host` / `Sec-Fetch-Site` behind a proxy or custom host.

**Cause**: state-changing requests need same-origin or allowed origins; plain HTTP nginx that rewrites `Host` breaks the match. Full rules: [`configuration.md`](configuration.md).

**Fix**:

1. `web_ui.external_base_url` = the URL you type in the browser; restart MCP.
2. nginx: `proxy_set_header Host $http_host;` and add the name to `network_security.trusted_hosts`.

Also [`deployment.md`](deployment.md).

## 20. A call ends with `MCP error -32001: Request timed out` after about two minutes

**Symptom**: ~120 s (Cursor IDE) or ~60 s (CLI agent); question may still be on the page.

**Cause**: client idle timeout. Server sends progress every 20 s (`Waiting for human feedback (N s)`)
when the client accepts it. Releases from 1.9.0 on send progress. CLI agent ignores progress (fixed 60 s).
Backend wait floor and `frontend_countdown`: [`configuration.md`](configuration.md#feedback).

**Fix**: answer sooner, lower `frontend_countdown` with panel open, or raise client timeout if available.
Log `等待任务完成:` shows the server limit (`超时: 280秒` with the default countdown of 240 s); a failure at 120 s with a limit above that → client timeout.

## 21. The Web UI page stops answering while a question is waiting

**Symptom**: `ERR_CONNECTION_REFUSED`, then recovery; log e.g.
`Web UI 没有响应（连续 3 次连接被拒绝），任务 <task_id> 仍在等待，正在重新启动（第 1/3 次）`.

**Cause**: Web UI died while waiting (shared `web_ui.port` across windows, `kill`, crash). Up to three
restarts; tasks restore from `data/tasks-<port>.json`. Failure → `重新启动 Web UI 失败` (often §1).

**Fix**: usually wait and reload; else `lsof -nP -iTCP:8080 -sTCP:LISTEN` (your `web_ui.port`).

## Still stuck?

1. [`SUPPORT.md`](../.github/SUPPORT.md)
2. Security: [`SECURITY.md`](../.github/SECURITY.md) (not a public issue)
3. [GitHub Discussion][disc]

[disc]: https://github.com/xiadengma/ai-intervention-agent/discussions
