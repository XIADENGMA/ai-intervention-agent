# 部署 Profile

Web UI 的两种运行方式：由 MCP 服务启动的桌面进程，或放在反向代理后面长期运行的进程。

## 本地桌面 Profile

这是默认方式。MCP 服务把 Web UI 作为独立进程启动：同一个二进制文件，以 `ai-intervention-agent web` 运行，主机、端口等设置是 MCP 服务从 `config.toml` 读出来的。这个进程自己提供 HTTP 服务，所以不用选 Web 服务器，也不用另外安装东西。它绑定配置的本机或局域网地址，只服务一个用户，退出时干净。绑定到回环地址以外时，会启用[令牌墙](#令牌墙)。

MCP 服务用 `--exit-when-unused` 启动 Web UI：没有 MCP 进程持有租约时，它自己退出
（见 [`architecture.zh-CN.md`](architecture.zh-CN.md)）。你手动启动的 Web UI 不带这个参数，
会一直运行到你停掉它。

适用于本地 CLI、VS Code、Cursor、Claude Desktop 和 SSH 隧道。

## 长期运行与反向代理 Profile

Web UI 需长期运行、远程访问、由 systemd 等进程管理器托管，或放在 nginx / Apache /
企业代理后面时使用。不要把普通 HTTP 成功当成 SSE 健康；用 `curl -N /api/events`
验证事件流。

```bash
ai-intervention-agent web --host 127.0.0.1 --port 8080
```

二进制文件自己提供 HTTP 服务。不需要另外运行 Web 服务器，也没有 worker 或超时设置。
用 SIGINT 或 SIGTERM 停止它。每个端口只运行一个进程，因为任务队列和 SSE bus 都在进程的内存里。
同一端口上的第二个进程起不来：它会打印端口已被占用，并以状态 1 退出。

代理有自己的地址时，传入公开地址，以及代理在 `Host` 里发送的名字：

```bash
ai-intervention-agent web --host 127.0.0.1 --port 8080 \
  --external-base-url https://aiia.example.com \
  --trusted-hosts aiia.example.com
```

`web` 从这些参数读取设置。它不读 `network_security.bind_interface`、`web_ui.port`、
`mdns.hostname` 和 `network_security.trusted_hosts`，也忽略
`AI_INTERVENTION_AGENT_WEB_UI_HOST` 和 `AI_INTERVENTION_AGENT_WEB_UI_PORT`。MCP 服务启动 Web UI 时，
读这些配置项和环境变量，再把它们作为下面的参数传进去：

- `--host`（默认 `127.0.0.1`）和 `--port`（默认 `8080`）：监听地址和端口。
- `--external-base-url`：代理或自定义域名后面的公开地址。
- `--trusted-hosts`：另外接受的 `Host` 值，用逗号分隔。
- `--mdns-hostname`（默认 `ai.local`）。

主机、`--mdns-hostname`、`--external-base-url` 和 `--trusted-hosts` 决定接受的 `Host`；
主机为 `0.0.0.0` 或 `::` 时，还接受本机网卡的 IP 地址，应用在每个请求到来时现查；
端口、`--external-base-url` 和配置项 `web_ui.external_base_url` 决定哪些来源可以发写请求（见
[troubleshooting.zh-CN.md](troubleshooting.zh-CN.md) 里的 `cross_origin_write_blocked`）。
改参数后需重启进程。`allowed_networks`、`blocked_ips`、`api_token` 和 `trusted_proxy_hops`
会在 `config.toml` 变化时重新读取，修改它们不用重启。

## SSE 代理要求

`/api/events` 为 Server-Sent Events。路由已输出 `Content-Type:
text/event-stream`、`Cache-Control: no-cache`、`X-Accel-Buffering: no`。nginx
仍需：

```nginx
location /api/events {
    proxy_pass http://127.0.0.1:8080;
    proxy_http_version 1.1;
    proxy_set_header Connection "";
    proxy_set_header X-Forwarded-For $remote_addr;
    proxy_buffering off;
    proxy_cache off;
    proxy_read_timeout 1h;
}
```

此块须保留 `proxy_set_header X-Forwarded-For`。否则访问控制会把流上的客户端
都当成 `127.0.0.1`（见[反向代理后面的客户端地址](#反向代理后面的客户端地址)）。

浏览器发来的改状态请求（`POST` / `PUT` / `PATCH` / `DELETE`，以及
`GET /api/feedback`）除非来自 Web UI 页面，否则返回
`403 cross_origin_write_blocked`。纯 HTTP 且代理改写 `Host` 时，设置
`web_ui.external_base_url`，或传原始 `Host` 并写入
`--trusted-hosts`（见
[故障排查 §19](troubleshooting.zh-CN.md#19-web-ui-里的按钮没反应浏览器里看到-403-cross_origin_write_blocked)）。

暴露到回环地址之外时，设置 `network_security.api_token`，尽量收窄
`network_security.allowed_networks`，可行时优先 SSH 隧道（见[令牌墙](#令牌墙)）。

## 反向代理后面的客户端地址

访问控制与限流依赖一个客户端 IP。远端连接看套接字地址；经本机代理的连接看
`X-Forwarded-For`。

客户端是 `network_security.trusted_proxy_hops` 从右数的那一项：

- `1`（默认）：Web UI 旁一层代理（nginx）。客户端是最后一项。
- `2`：CDN → nginx → Web UI。nginx 须用 `$proxy_add_x_forwarded_for`。
- `0`：不信任 `X-Forwarded-For`；经代理的请求都算 `127.0.0.1`。

项数不足时取第一项。有效值 0–8，非法按 `1` 处理并打 warning。约 2 秒生效。
填得比实际多时，访问者自己写的一项会被当成客户端。

代理须追加它看到的地址。安全写法：

```nginx
location / {
    proxy_pass http://127.0.0.1:8080;
    proxy_set_header X-Forwarded-For $remote_addr;
    # proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
}
```

原样传递 `$http_x_forwarded_for` 不安全。没有这个头时，每个访客看起来都是 `127.0.0.1`。

Web UI 不修改 `X-Forwarded-For`。它只在来自本机的连接上信任这个头。

仅本机路由同样看该 IP：`POST /api/system/rotate-api-token`、
`GET /api/system/api-token-info`，以及无有效 API token 时的
`POST /api/system/log-level`、`POST /api/system/open-config-file`、
`GET /api/system/open-config-file/info`。在服务器上执行，例如
`curl http://127.0.0.1:8080/api/system/api-token-info`。后三个路由也接受 API token。
`trusted_proxy_hops = 0` 时经代理的流量都算本机。

请求从 `127.0.0.1` 来，带着 `X-Forwarded-Proto`、`Forwarded` 或 `X-Real-IP`，却没有可用的
`X-Forwarded-For`，说明代理没有说访问者是谁。`trusted_proxy_hops` 是 1 或更大时，令牌墙和上面这些
路由把这个访问者当成另一台电脑：开着的令牌墙要求出示 token，路由回 `403`（接受 API token 的
三个路由认 token；`rotate-api-token` 和 `api-token-info` 从不认），日志里记一次 `WARNING`。
请在代理里加上 `proxy_set_header X-Forwarded-For $remote_addr;`。一个请求没带任何代理头，那是本机上的程序或浏览器。

## 令牌墙

Web UI 监听的地址不是回环地址时，对每个不在本机的客户端回 `401`，直到客户端出示 `network_security.api_token`。
监听回环地址时没有令牌墙。你手动启动的 Web UI，这个地址是 `--host`；MCP 服务启动的 Web UI，是
`network_security.bind_interface` 或 `AI_INTERVENTION_AGENT_WEB_UI_HOST`。
`allowed_networks` 和 `blocked_ips` 的检查在前：不在 `allowed_networks` 里的客户端（默认是本机加私有网段
`192.168.0.0/16`、`10.0.0.0/8`、`172.16.0.0/12`），或在 `blocked_ips` 里的客户端，得到的是 `403`，不是 `401`。
规则、登录步骤和开放的路径见 [`configuration.zh-CN.md`](configuration.zh-CN.md#令牌墙)。部署时：

- **监听地址**：令牌墙看 `--host`，手动启动的 `web` 不读 `bind_interface`。配置里写 `0.0.0.0`，
  不会为它开启令牌墙；`web --host 0.0.0.0` 则不管配置怎么写都会开启。让进程只监听 `127.0.0.1`，
  或者传入它该监听的地址。
- **本机上的代理**，Web UI 在 `127.0.0.1`：没有令牌墙。登录和 TLS 由代理负责。请让代理连 `127.0.0.1`。
  监听 `0.0.0.0` 的 Web UI 把这台电脑网卡的地址算作本机，所以代理若通过其中一个地址连接、
  又不发 `X-Forwarded-For`、`Forwarded` 或 `X-Real-IP`，看起来就像本机的浏览器，它的访问者不用 token 就能通过。
- **另一台电脑上的代理**，Web UI 在局域网地址：客户端就是代理，所以代理要在每个请求里出示
  token：`proxy_set_header X-API-Token "<token>";`。这样代理的每个访问者都能通过，
  所以代理要自己让访问者登录。
- **TLS 与 cookie**：Web UI 只说普通 HTTP，自己不结束 TLS。只有本机上的代理自己结束 TLS、
  并发 `X-Forwarded-Proto: https` 时，会话 cookie 才带 `Secure`（`trusted_proxy_hops` 是 1 或
  更大，默认就是）。别的地址发来的这个头不信。另一台电脑上的代理，或不发这个头、再用普通 HTTP
  连 Web UI 的代理，cookie 就没有 `Secure`。这种部署里让 Web UI 留在 `127.0.0.1`，由代理负责登录。
- **监控**：`/api/health` 和 `/api/system/health` 保持开放。另一台电脑上的采集器要为
  `/api/system/metrics` 出示 token。

## 验证清单

```bash
curl -i http://127.0.0.1:8080/api/system/health
curl -N http://127.0.0.1:8080/api/events
cargo xtask contract verify sse
```

最后一条命令需要一份仓库克隆。它把录制好的 SSE 场景对着二进制文件重放。

从另一台机器（非服务器本机）：

```bash
curl -i http://<代理地址>/api/system/api-token-info
```

应返回 `403`；[令牌墙](#令牌墙)启用时返回 `401`，因为令牌墙先应答。返回 `200` 表示人人都被当成 `127.0.0.1`：先修好代理头和
`trusted_proxy_hops`，因为应用看不到真实地址时，`blocked_ips` 分不出访问者。
返回 `403` 之后，再把该机器写入 `network_security.blocked_ips`，并确认事件流同样拒绝：

```bash
curl -i -m 3 http://<代理地址>/api/events
```

健康流会立刻输出 `: connected`，空闲时每 25 秒一条 `event: heartbeat`。
几秒内没有首条注释，说明前面有组件在缓冲 SSE。

`BroadcastChannel` 可用时同源标签页共享一条 `EventSource`，避开 HTTP/1.x
每浏览器 SSE 连接上限；否则各标签页直连。
