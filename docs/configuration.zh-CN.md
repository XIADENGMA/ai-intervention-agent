## 配置文件说明

AI Intervention Agent 使用 **TOML** 配置文件，用于配置通知、Web UI、安全策略与超时行为。

默认模板：`config.toml.default`。

### 配置文件名

- 推荐：`config.toml`
- 向后兼容：`config.jsonc`、`config.json`（首次加载时自动迁移为 TOML）

### 配置文件位置与查找顺序

查找策略会根据运行方式变化。检测顺序如下，**先匹配的赢**：

| #   | 来源                                         | 模式             | 触发条件                                                                                                                                                |
| --- | -------------------------------------------- | ---------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1   | `AI_INTERVENTION_AGENT_CONFIG_FILE` 环境变量 | （任意）         | 设置了任意值；支持绝对文件路径或目录                                                                                                                    |
| 2   | `AI_INTERVENTION_AGENT_DEV_MODE=1`           | 强制 **dev**     | 在仓库内开发，希望即便从仓库外启动也使用 `./config.toml`                                                                                                |
| 3   | `AI_INTERVENTION_AGENT_USER_MODE=1`          | 强制 **user**    | 虽然进程启动目录在仓库内，但希望以「用户安装」语义运行（例如 systemd 服务）                                                                             |
| 4   | `UVX_PROJECT` 环境变量（旧）                 | 强制 **user**    | 部分老 uvx runner 会注入；保留向后兼容                                                                                                                  |
| 5   | 自动检测的隔离运行时                         | **user**         | `sys.executable` 位于 `~/.local/share/uv/tools/…` / `~/.local/share/pipx/venvs/…` / `~/.cache/uv/builds-…` 或模块位于 `site-packages` / `dist-packages` |
| 6   | 仓库 checkout 启发式                         | **dev**          | `pyproject.toml` + `server.py` 与 `config_manager.py` 同目录，**且**当前 shell `cwd` 在该目录树内                                                       |
| 7   | 默认                                         | **user**（安全） | 其他情况—永远不会在陌生人的 `cwd` 写入 `config.toml`                                                                                                    |

#### 强制指定（所有模式）

```bash
# 锁定到具体文件
AI_INTERVENTION_AGENT_CONFIG_FILE=/path/to/config.toml

# 或目录；会自动追加 `config.toml`
AI_INTERVENTION_AGENT_CONFIG_FILE=/path/to/dir/

# 在仓库外强制 dev 模式（例如 CI shell 里）
AI_INTERVENTION_AGENT_DEV_MODE=1

# 在仓库内强制 user 模式（例如 systemd 服务从 /opt/aiia 运行仓库代码）
AI_INTERVENTION_AGENT_USER_MODE=1
```

如果 `AI_INTERVENTION_AGENT_CONFIG_FILE` 里的路径根本检查不了（落在你进不去的目录里、某一段超出
文件系统上限、`~用户` 不存在），这个变量会被忽略，并打一条写明变量名和原因的 `WARNING`，改用表里的
标准位置；你给的那个路径不会被创建任何东西。路径只是不存在时照写的路径使用，文件会创建在那里。

`UV_TOOL_DIR`、`UV_CACHE_DIR`、`PIPX_HOME`、`PIPX_LOCAL_VENVS` 也会被识别：
即使你修改过这些工具的默认安装目录，只要 `sys.executable` 在它们下面，agent
就会按「已安装」处理，不需要你设置任何额外环境变量。

#### uvx / `uv tool install` / pipx 模式（推荐给普通用户）

- **只使用**「用户配置目录」中的全局配置。
- 若文件不存在，会自动复制包内的 `config.toml.default` 创建默认配置。
- `~/.local/share/uv/tools/<name>/`、`~/.local/share/pipx/venvs/<name>/`、
  `~/.cache/uv/builds-…` 都会自动识别，不需要设置任何环境变量。

#### 开发模式（从仓库运行）

dev 模式内部优先级顺序：

1. 当前目录 `./config.toml`
2. 当前目录 `./config.jsonc`（向后兼容，自动迁移）
3. 当前目录 `./config.json`（向后兼容，自动迁移）
4. 用户配置目录（同上优先级）
5. 都不存在时，会在用户配置目录创建 `config.toml`

> 提示（避免“改了配置但不生效”的误解）
> Web UI 的「设置 → 配置」会显示**当前进程实际读取的配置文件路径**。
> 如果你希望在开发模式下也强制使用某一份全局配置，请用环境变量指定具体文件路径，例如：
>
> - Linux：`AI_INTERVENTION_AGENT_CONFIG_FILE=~/.config/ai-intervention-agent/config.toml`
> - macOS：`AI_INTERVENTION_AGENT_CONFIG_FILE=~/Library/Application Support/ai-intervention-agent/config.toml`
> - Windows：`AI_INTERVENTION_AGENT_CONFIG_FILE=%APPDATA%/ai-intervention-agent/config.toml`

> 提示（避免“我改了 config.jsonc 但没生效”）
> 同一目录如果同时存在 `config.toml` 和 `config.jsonc`（或 `config.json`），TOML 优先；
> agent 启动时会打印 `WARNING` 列出被忽略的旧格式文件。迁移完成后请删除或重命名旧文件。

### 修改何时生效

MCP 服务端和它启动的 Web UI 各自每 2 秒检查一次配置文件的修改时间，所以大多数修改
无需重启就会作用到正在运行的安装上；少数设置只在进程启动时读取一次。

| 设置                                                                                                                         | 何时生效                                                                                                                            |
| ---------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------- |
| `notification.*`                                                                                                             | Web UI：约 2 秒内。MCP 服务端：每次反馈请求之前                                                                                     |
| `feedback.*`                                                                                                                 | MCP 服务端：每次反馈请求。Web UI：使用默认倒计时的未完成任务在页面加载后约 2 秒内跟随 `frontend_countdown`                          |
| `web_ui.language`                                                                                                            | 约 2 秒内                                                                                                                           |
| `web_ui.http_request_timeout`、`http_max_retries`                                                                            | MCP 服务端：HTTP 客户端会重建，下一次请求使用新值                                                                                   |
| `network_security.allowed_networks`、`blocked_ips`、`access_control_enabled`、`trusted_proxy_hops`、`api_token`              | 正在运行的 Web UI 约 2 秒内应用新规则                                                                                               |
| `web_ui.port`、`network_security.bind_interface`、`network_security.trusted_hosts`、`mdns.*`、`web_ui.log_level`               | 进程启动时读取一次：请重启 MCP 服务端                                                                                               |

重启 MCP 服务端会停止它启动的 Web UI，下一次反馈请求会用新值再启动一个。如果有 Web UI
在它的 MCP 服务端之后还活着（服务端是被杀掉而不是正常停止的），它会继续使用旧值和旧端口：
把它也停掉，参见 [故障排查 第 1 条](troubleshooting.zh-CN.md#1-web-ui-启动失败端口被占用)。

代理也会写这个文件：通过 Web UI 或接口做的修改；进程退出时只写还没来得及保存的修改，没有改动就不碰文件（R1005）。它是在你写的内容上改，所以注释和各段的先后顺序会保留。用点号键写的文件（`notification.sound_volume = 80`、`notification.enabled = true`）或被别的表隔开的段，保存后值不变、排版也不变；用内联表写的段（`web_ui = {port = 8080}`）保存后值不变，写成普通的 `[web_ui]` 段。保持原排版会改变文件的意思时（已知的是：内联表后面跟着别的段的点号键），整份文件按当前生效的设置重新写一遍，不保留注释，日志里有一条 `WARNING` 说明；连这样写出的内容读回来也和设置对不上，就什么都不写，文件保持原样（R917）。通过 Web UI 做的修改约 3 秒后写入；在这之间文件被改过（手动或别的进程），以文件为准：Web UI 的这次修改作废，文件重新加载，日志里有一条点名文件的 `WARNING`。`network_security` 的修改（API 令牌、访问规则）立即写入，改在文件当时的内容上（R1003）。

### 环境变量覆盖

为方便 `uvx`、Docker、systemd 等「难以直接修改 `config.toml`」的运行场景，
以下 env vars 会在进程启动时一次性覆盖对应的 `config.toml` 值（在
`get_web_ui_config()` 内应用，并随 10 秒 TTL 缓存一同保留）。

| 环境变量                                | 覆盖项            | 类型 / 范围             | 说明                                                                |
| --------------------------------------- | ----------------- | ----------------------- | ------------------------------------------------------------------- |
| `AI_INTERVENTION_AGENT_WEB_UI_HOST`     | `network_security.bind_interface` | string  | Web UI 监听的地址。典型值：`127.0.0.1`（loopback）/ `0.0.0.0`（局域网 / SSH 远程访问） |
| `AI_INTERVENTION_AGENT_WEB_UI_PORT`     | `web_ui.port`     | int，`[1, 65535]`       | 越界或非数字会记 WARNING 并忽略，server 继续用 `config.toml` 中的值 |
| `AI_INTERVENTION_AGENT_WEB_UI_LANGUAGE` | `web_ui.language` | `auto` / `en` / `zh-CN` / `zh-TW` | 强制设置 Web UI 语言，忽略系统 locale 与已保存的偏好                |

Server runtime 选择刻意**不是** env-var override。本地桌面 profile 继续使用
`WebFeedbackUI.run()`；需要长期运行 / 远程访问时，应按
[`deployment.zh-CN.md`](deployment.zh-CN.md) 用 WSGI server 启动
`ai_intervention_agent.web_ui_wsgi:create_app`。

非法值**仅 WARNING，不抛异常**：env override 是「便利路径」，shell profile 里
打错一个字符不应该让 MCP server 起不来。原 `config.toml` 值会保留，且 WARNING
行会写到 stderr，让你能在日志反查 typo。

#### 示例：SSH 远程绑定到非默认端口

```bash
export AI_INTERVENTION_AGENT_WEB_UI_HOST=0.0.0.0
export AI_INTERVENTION_AGENT_WEB_UI_PORT=18080
uvx ai-intervention-agent
```

> **安全提示 —— 绑定非 loopback 地址时。** 设置
> `AI_INTERVENTION_AGENT_WEB_UI_HOST=0.0.0.0`（或任何非 `127.0.0.1`
> 地址）会把 `/api/get-notification-config` 之类的端点暴露给同网段所有
> 机器。这些响应包含 `notification.bark_device_key` 等 user-specific
> 凭证。绑定到 loopback 之外时建议的加固：
>
> 1. 在 `config.toml` 把 `network_security.allowed_networks` 设置为你
>    实际信任的最小 CIDR（例如 `["192.168.1.0/24"]`）。默认值
>    （loopback 加内网网段 `192.168.0.0/16`、`10.0.0.0/8`、`172.16.0.0/12`）
>    **不会**被 `*_WEB_UI_HOST` env var 覆盖——它们是相互独立的两层。
> 2. 优先考虑 `ssh -L 18080:127.0.0.1:18080` 隧道，而不是直接 bind
>    `0.0.0.0`——从远端机器上访问的体验一样，端口却完全不暴露。
> 3. `ai-intervention-agent --print-config` 会自动 redact 敏感 key，
>    但运行中的 HTTP API **不会**——边界 redaction 故意没启用，否
>    则 settings 面板就没法 round-trip 已有配置值。

#### 示例：容器里发布端口

容器发布的端口，是经过容器自己的网络地址到达 Web UI 的，不走回环地址，所以默认的 `127.0.0.1` 从容器外面什么也连不上。要在容器里设置监听地址，并且只在宿主机的回环地址上发布端口（本项目没有提供容器镜像；下面的命令只是说明要紧的两个设置）：

```bash
docker run -e AI_INTERVENTION_AGENT_WEB_UI_HOST=0.0.0.0 -p 127.0.0.1:8080:8080 <your-image>
```

`config.toml` 里写 `bind_interface = "0.0.0.0"` 效果一样（默认值只在没写这个键时才起作用）。不要用不带地址的 `-p 8080:8080` 发布：Docker 会在宿主机的所有地址上打开这个端口，能连到宿主机的人都能打开显示 Bark device key 的页面。访问控制也补不上：取决于容器运行时和网络模式，Web UI 看到的连接来源地址可能是容器网络的网关，而不是访问者本人的地址，这时 `allowed_networks` 和 `blocked_ips` 分不出谁是谁。要从另一台机器访问，用 SSH 隧道连到宿主机的回环端口，或者在宿主机上放一个把访问者地址传过来的反向代理（见 [deployment.zh-CN.md](deployment.zh-CN.md)）。

#### 验证当前生效的配置

两条互补的可观测路径会告诉你同一件事：

```bash
# 本地 CLI：把 merged 配置 + 活跃 env 覆盖 dump 成 JSON
ai-intervention-agent --print-config | jq

# 运行中进程：通过 health 端点暴露的同一组字段
curl -s http://127.0.0.1:8080/api/system/health | jq '{config_file_path, web_ui_env_overrides}'
```

两条路径都刻意省略 `network_security` 段（敏感字段），返回的是 **merge 后**
的值——即进程实际绑定的，而不是 `config.toml` 里写的原值。如果两者
不一致，那 CLI 回答的是"下一次重启的行为"，health 端点回答的是
"当前进程的行为"；正常情况下两者一致。

要把同一组数据接入 **Prometheus / Grafana / Datadog OpenMetrics** 监控栈，
另有 `/api/system/metrics` 端点以 Prometheus 0.0.4 exposition format 输出
（R186）：

```yaml
# prometheus.yml
scrape_configs:
  - job_name: ai-intervention-agent
    metrics_path: /api/system/metrics
    static_configs:
      - targets: ["localhost:8080"]
    scrape_interval: 15s
```

所有 metric 都以 `aiia_*` 前缀命名（process / SSE / TaskQueue / 错误 /
notification per-provider）。任何子系统探测失败仅会让对应 metric 行缺失，
端点本身永远 200——监控会通过 metric staleness 自动 alert，而不会因为
某次内部 transient 错误把整个 target 标 red。

#### 其他 env vars（已在别处文档化）

- `AI_INTERVENTION_AGENT_LOG_LEVEL` —— 覆盖 `web_ui.log_level`，对 MCP 服务端和
  Web UI 进程都生效（各自在启动时读取一次）。VS Code 插件用户改 VS Code 设置里的
  `ai-intervention-agent.logLevel`。
- `AI_INTERVENTION_AGENT_OPEN_WITH` —— 决定「用 IDE 打开配置文件」按钮调用的
  IDE，详见 [`docs/troubleshooting.zh-CN.md`](troubleshooting.zh-CN.md)。
- 路径探测类 env vars（`AI_INTERVENTION_AGENT_CONFIG_FILE`、`*_DEV_MODE`、
  `*_USER_MODE`、`UVX_PROJECT`）—— 详见上面的查找顺序表格。

#### 运维 / 调试 env vars

- `AIIA_SSE_SCHEMA_VALIDATE`（R205 / Cycle 9 · F-204-1；R210 文档）
  —— SSE bus emit-site schema 验证 opt-in 开关。取值：`off`
  （默认 —— 零开销，与 R198 历史行为一致），`warn`（每次 emit
  都验证，违规走 `WARNING` log + `_schema_violation_total` 计
  数器累加；emit 仍 fanout 不阻塞），`strict`（同 warn 但违规
  走 `ERROR` log 让 alertmanager 按 severity 区分路由；**不抛异
  常**——`_SSEBus.emit()` 是 fire-and-forget 契约, 多数 emit-site
  无 `try/except` 包裹，raise 会让 production 挂掉）。无效值
  → fall back `off` + 启动 `WARNING` 一次。**进程启动时读一次**
  （Twelve-Factor sticky），启动后改 env var 不生效，必须重启。
  计数器通过 `/api/system/sse-stats` JSON（`schema_violation_total`）与
  `/api/system/metrics` 里的 Prometheus 计数器 `aiia_sse_schema_violation_total`
  （R207 / Cycle 10 · F-205-2，**omit-when-off** —— 用
  `absent(aiia_sse_schema_violation_total)` 可分清「监控关闭」vs「监控开启且 0
  violation」两类 ops 状态）暴露。一条 emit 多字段错只算 1 次 violation（避免噪声
  膨胀）。
- `AI_AGENT_ENABLE_SWAGGER` —— 交互式 API 文档的 opt-in 开关。`1`、`true`、`yes`、`on`（不区分大小写，忽略首尾空格）
  为开启；其它取值或没设置都是关闭。开启时 Web UI 在 `/apidocs/` 提供 Swagger UI，在 `/apispec_1.json` 提供
  OpenAPI 文档；关闭（默认）时不导入 `flasgger`（启动少约 75 ms，R23.3），`/apidocs/` 返回一个简短页面，
  写明怎么打开，并链到 [API 文档](api.zh-CN/index.md)。**Web UI 进程启动时读一次**。这个进程继承启动它的
  MCP 服务器的环境，所以要写在 MCP 服务器条目的 `env` 里，然后重启。
- `AIIA_BUILD_ID` —— 一段自由文本（提交哈希、CI 构建号），Web UI 把它作为 `build_id` 放在
  `GET /api/capabilities` 的返回里；没设置时为空字符串。没有别处读它。

### 跨平台用户配置目录

- Linux：`~/.config/ai-intervention-agent/`
- macOS：`~/Library/Application Support/ai-intervention-agent/`
- Windows：`%APPDATA%/ai-intervention-agent/`

> **macOS 上 `.config/` 残留兼容（R113 + R686 + R703）**
>
> 如果你的 macOS 上存在 `~/.config/ai-intervention-agent/config.toml`（可能是早期
> 版本残留、跨平台 dotfiles 抄过来、或第三方安装脚本硬编码了 XDG 风格路径），agent
> 始终以标准路径 `~/Library/Application Support/...` 为准：
>
> 1. **标准路径 + legacy 同时存在、内容一致** → 使用标准路径，legacy 文件自动重命名
>    为 `config.toml.migrated-<时间戳>` 备份（幂等，一次性消除歧义，之后不再提示）。
> 2. **标准路径 + legacy 同时存在、内容不一致** → 使用标准路径，并打印 `WARNING`
>    说明 legacy 文件位置，由你人工确认后清理（程序不擅自合并/覆盖）。
> 3. **仅 legacy 存在** → **自动迁移**：把 legacy 文件复制到标准路径（保留元数据），
>    原文件重命名为 `*.migrated-<时间戳>` 备份，之后使用标准路径。仅当迁移失败
>    （权限 / 只读卷）才临时采用 legacy 路径并打印手动迁移命令。
>
> Linux 用户不受影响——`~/.config/` 在 Linux 上是 XDG 标准，本检测仅 macOS 触发。
>
> **R703 两条守卫（修复 v1.8.2 "配置活不过重启"事故）**
>
> - **macOS 标准路径对 `XDG_CONFIG_HOME` 免疫**：platformdirs >= 4.5.0 在 macOS 上
>   会让 `XDG_CONFIG_HOME` 覆盖 Apple 标准路径。若你的 shell 导出了
>   `XDG_CONFIG_HOME=~/.config`，"标准路径"与 legacy 路径会解析到**同一个文件**，
>   R686 的内容一致性检查变成同文件自比恒真，每次启动都把唯一配置改名迁移掉再重建
>   默认值。R703 起 macOS 标准路径**恒为** `~/Library/Application Support/...`，
>   不受 `XDG_CONFIG_HOME` 影响；在 macOS 上想自定义位置请使用最高优先级的
>   `AI_INTERVENTION_AGENT_CONFIG_FILE` 环境变量。
> - **同一物理文件守卫**：标准路径与 legacy 命中同一物理文件时（如把
>   `~/.config/ai-intervention-agent` 软链到标准目录的 dotfiles 用户），跳过
>   退休/迁移逻辑直接使用该文件，绝不改名唯一真身。

### 文件权限

`config.toml` 里可能放着密钥——`notification.bark_device_key` 和 `network_security.api_token`——所以代理新建它时只给属主读写（`0600`），不看进程的 `umask`。它写的其他可能带密钥或提示词正文的文件也一样：由旧的 `config.jsonc` / `config.json` 迁移出来的 `config.toml`、`backup_config()` 写出的备份（里面有 `api_token`）、`notification_inflight.json`（还没送达的通知的标题和正文）。

已经存在的文件保持原来的模式：编辑和保存都不会放宽或收紧它（R827）。旧版本给你的 `config.toml` 建成了 `0644` 或 `0666` 的话，执行一次 `chmod 600 config.toml`——在别人也能登录的机器上，否则其他账号都读得到你的 Bark device key 和 API token。备份和 `notification_inflight.json` 是代理自己生成的，每次重写都会顺带收紧。

## 向后兼容

项目会兼容旧版配置项（便于升级）：

- **feedback**
  - `timeout` → `backend_max_wait`
  - `auto_resubmit_timeout` → `frontend_countdown`
- **web_ui**
  - `max_retries` → `http_max_retries`
  - `retry_delay` → `http_retry_delay`
  - `timeout` → `http_request_timeout`
- **network_security**
  - `enable_access_control` → `access_control_enabled`

旧名称只在文件里没有写对应新名称时才生效：两个都写了，以新名称为准（哪怕新名称的值恰好等于默认值）。旧键在文件里保持原样，加载时（以及把 `config.jsonc` / `config.json` 迁移成 TOML 时）在内存里把它的值复制给新名称，日志里每个这样的键有一条 `INFO` 说明。注意：代理保存配置时（通过 Web UI 或接口改了设置）会把填满默认值的配置写回文件，写回去的是复制过来的值，所以旧值不会被默认值盖掉；但文件里新名称已经带着默认值时，无法和"你自己选了这个值"区分开，想让旧名称生效就删掉新名称那一行（R795）。

配置在加载时会进行校验与范围裁剪（超出范围会自动调整到边界值）。完全读不出来的值（例如把布尔项写成 `""` 或 `"maybe"`）只让这一项回到默认值，日志里有一条指明键名的警告；同一段里的其他项照常校验、生效（R791）。

## 配置段说明

### `notification`（通知）

控制 Web/声音/系统通知/Bark 推送。

| 配置项                    | 类型    | 默认值                            | 说明                                                                                        |
| ------------------------- | ------- | --------------------------------- | ------------------------------------------------------------------------------------------- |
| `enabled`                 | boolean | `true`                            | 通知总开关                                                                                  |
| `debug`                   | boolean | `false`                           | 调试模式（仅影响通知模块的日志详细程度）                                                    |
| `web_enabled`             | boolean | `true`                            | 浏览器通知                                                                                  |
| `auto_request_permission` | boolean | `true`                            | 页面加载时自动请求通知权限                                                                  |
| `web_icon`                | string  | `"default"`                       | `"default"` 或自定义图标 URL                                                                |
| `web_timeout`             | number  | `5000`                            | Web 通知显示时长（毫秒），范围 `[1, 600000]`                                                |
| `system_enabled`          | boolean | `false`                           | 桌面系统通知（需要 `plyer`，macOS 另需 `pyobjus`）；仅在开启时发送，不可用时启动日志告警    |
| `macos_native_enabled`    | boolean | `true`                            | macOS 原生通知（主要由 VS Code/Cursor 插件侧使用）                                          |
| `sound_enabled`           | boolean | `true`                            | 声音通知                                                                                    |
| `sound_mute`              | boolean | `false`                           | 静音                                                                                        |
| `sound_file`              | string  | `"default"`                       | 声音文件 key/name（例如 `"default"`、`"deng"`）                                             |
| `sound_volume`            | number  | `80`                              | 范围 `[0, 100]`                                                                             |
| `mobile_optimized`        | boolean | `true`                            | 移动端优化                                                                                  |
| `mobile_vibrate`          | boolean | `true`                            | 移动端震动（浏览器通常要求用户交互后才允许）                                                |
| `bark_enabled`            | boolean | `false`                           | 启用 Bark 推送                                                                              |
| `bark_url`                | string  | `""`                              | 必须以 `http://` 或 `https://` 开头                                                         |
| `bark_device_key`         | string  | `""`                              | `bark_enabled=true` 时必填                                                                  |
| `bark_icon`               | string  | `""`                              | 可选                                                                                        |
| `bark_action`             | string  | `"none"`                          | `none` / `url` / `copy`，或点开时打开的完整 `http(s)://` 地址                               |
| `bark_url_template`       | string  | `"{base_url}/?task_id={task_id}"` | `bark_action="url"` 且事件没有显式 URL 时使用；支持 `{task_id}`、`{event_id}`、`{base_url}` |
| `retry_count`             | number  | `3`                               | Bark / 系统通知发送失败后的重试次数（不含首次），范围 `[0, 10]`                             |
| `retry_delay`             | number  | `2`                               | 重试间隔秒数，范围 `[0, 60]`                                                                |
| `bark_timeout`            | number  | `10`                              | 请求超时秒数，范围 `[1, 300]`                                                               |

Bark 请求直接发往 `bark_url`，不读 `HTTP_PROXY`、`HTTPS_PROXY`、`ALL_PROXY` 和操作系统的代理设置，也没有代理选项；网络只能经代理访问外网时见[故障排查 §4](troubleshooting.zh-CN.md#4-通知没响web--声音--系统--bark)。

`bark_url` 为空表示没有设置 Bark：什么都不会发送。网页设置页和 VS Code 面板在这种情况下显示 `https://api.day.app/push`，并在下一次保存时把它写进来；`bark_url_template` 为空表示不给通知加链接，两个界面保存时都用默认模板而不是空值；直接改 `config.toml` 或调用 REST 接口的客户端，写什么就是什么。

#### Bark 推送选项

这些选项决定 Bark 推送的样子。每一项在取默认值时都不会写进请求，所以一项都没设置的配置，发出的请求和以前逐字节相同（`bark_retract` 不是推送的参数，它开着时只给属于任务的推送加一个 `id`）。值在读取时检查：`config.toml` 里 Bark 用不了的值（不在列表里的级别、格式不对的图片地址）回到默认值，一处笔误不会让整段配置失效；REST 接口（`POST /api/update-notification-config` 和 `POST /api/test-bark`）则拒绝它，返回 `400` 和字段名。

网页设置页的 Bark 部分有一个名为“推送选项”的折叠区，位于测试按钮上方，全部选项都在里面。页面在保存前检查每个值：Bark 用不了的铃声名或图片地址会被拒绝并给出一条简短提示，输入框恢复为已保存的值。音量输入框只在级别为 `critical` 时显示，因为 Bark 只在这个级别读取音量。测试按钮按输入框里的值发送这些选项，`bark_retract` 除外。VS Code 扩展的设置面板里有同样的折叠区，输入框和检查都一样。

| 配置项            | 类型    | 默认值      | 说明                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| ----------------- | ------- | ----------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `bark_level`      | string  | `"default"` | `default` / `active` / `timeSensitive` / `passive` / `critical`。`default` 不发送级别（Bark 按 `active` 处理）；`critical` 静音时也响铃，要在 Bark App 里允许重要警告                                                                                                                                                                                                                                                                                                                                                   |
| `bark_volume`     | number  | `5`         | 范围 `[0, 10]`。只在级别是 `critical` 时发送，其他级别 Bark 不读                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| `bark_sound`      | string  | `""`        | 铃声名，如 `minuet`（字母、数字、`.`、`_`、`-`，最长 64 个字符）。留空用 Bark App 里选的铃声                                                                                                                                                                                                                                                                                                                                                                                                                            |
| `bark_call`       | boolean | `false`     | 连续响铃约 30 秒，而不是响一次                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| `bark_group`      | string  | `""`        | 通知分组，最多 100 个字符。留空不发送                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| `bark_is_archive` | string  | `"default"` | `default` / `always` / `never`：Bark 是否把这条推送存进历史。`default` 由 Bark App 里的设置决定                                                                                                                                                                                                                                                                                                                                                                                                                         |
| `bark_ttl`        | number  | `0`         | 存档推送在 Bark 历史里保留的秒数，范围 `[0, 31536000]`。`0` 不发送 `ttl`，因为 Bark 把 `ttl` 小于等于 0 理解为"这条推送不保存"                                                                                                                                                                                                                                                                                                                                                                                          |
| `bark_subtitle`   | string  | `""`        | 标题下面的一行，最多 100 个字符。留空不发送                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| `bark_image`      | string  | `""`        | 要显示的图片地址，`http://` 或 `https://` 开头，不含空白，最长 2048 个字符。Bark 下载图片最多等 10 秒                                                                                                                                                                                                                                                                                                                                                                                                                   |
| `bark_markdown`   | boolean | `false`     | 把提示词（前 4000 个字符）按 Markdown 发送，截到约 3 KB，使整条推送不超过苹果推送服务接受的 4096 字节。Bark 显示渲染后的文字，代替 100 个字符的摘要。推送的其余部分（过长的图片地址、副标题、分组）占掉空间，剩下的装不下摘要时，不发送 Markdown                                                                                                                                                                                                                                                                        |
| `bark_retract`    | boolean | `false`     | 任务结束（已回答、超时或被取消）时把它的推送从手机上撤下来：一条静默推送会同时删掉通知和它在 Bark 历史里的记录。开着的时候，属于某个任务的推送会带一个 `id`。需要 Bark 1.5.2 及以上、bark-server 2.2.5 及以上，并在手机上允许 Bark 的“后台 App 刷新”；更旧的服务器会把删除显示成一条空消息。MCP 服务在任务还在等待时退出，也会撤回（最多等 1.5 秒）。撤回是尽力而为：iOS 可能延迟或丢弃静默推送，被强制杀死的进程发不出撤回，关掉 Bark 后手机上已有的推送也不会再被撤回。测试按钮发的推送不属于任何任务，所以不会被撤回 |

### `web_ui`（Web UI）

控制 Web UI 的监听与 HTTP 客户端行为。

| 配置项                 | 类型    | 默认值      | 说明                                                                                                                                                                                                                                                                                   |
| ---------------------- | ------- | ----------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `language`             | string  | `"auto"`    | 界面语言；`"auto"` 自动检测（浏览器 `navigator.language` / VS Code `vscode.env.language`），可显式设为 `"en"` / `"zh-CN"` / `"zh-TW"`。新请求推送（Bark、系统通知、声音）的标题也跟随它；没有浏览器可问时，`"auto"` 取操作系统的显示语言（macOS 的“首选语言”、Windows 的界面语言，其余看 `LANGUAGE` / `LC_ALL` / `LC_MESSAGES` / `LANG`），不是我们支持的语言时用英文（R830）。服务端写回页面或 VS Code 面板的文字（被拒绝的答案、不合规的设置）用该页面或面板显示的语言（R987）                                                                                                                                                  |
| `host`                 | string  | `127.0.0.1` | 不是监听地址：Web UI 监听的是 `network_security.bind_interface`（默认 `127.0.0.1`），只要它存在就会忽略本项，而合并过默认值的配置里它总是存在。见下面的“Host 选择规则”。                                                                                                                                                               |
| `port`                 | number  | `8080`      | 范围 `[1, 65535]`                                                                                                                                                                                                                                                                      |
| `debug`                | boolean | `false`     | **目前未生效**：值会被校验，但没有任何地方读取它。Web UI 从不以 Flask 调试模式运行，与本项的值无关；想要更多日志请调高 `log_level`。通知模块另有自己的 `[notification]` 下的 `debug` |
| `http_request_timeout` | number  | `30`        | HTTP 请求超时（秒），范围 `[1, 600]`                                                                                                                                                                                                                                                   |
| `http_max_retries`     | number  | `3`         | HTTP 最大重试次数，范围 `[0, 20]`                                                                                                                                                                                                                                                      |
| `http_retry_delay`     | number  | `1.0`       | HTTP 重试间隔（秒），范围 `[0, 60]`。**目前未生效**：值会被校验，但没有任何地方读取它。`http_max_retries` 的重试按 httpx 固定的间隔等待（0、0.5、1.0、2.0 … 秒），与本项的值无关                                                                                                        |
| `log_level`            | string  | `"WARNING"` | MCP 服务端和 Web UI 进程的日志级别，各自在启动时读取一次，所以修改后需要重启 MCP 服务端。大小写不敏感，有效值：`"DEBUG"` / `"INFO"` / `"WARNING"` / `"ERROR"` / `"CRITICAL"`。可被环境变量 `AI_INTERVENTION_AGENT_LOG_LEVEL` 覆盖（env 优先）。VS Code 扩展使用方应改 VS Code 设置里的 `ai-intervention-agent.logLevel`（独立维度）。 |
| `external_base_url`    | string  | `""`        | 通知点击跳转使用的外部 Web UI 基地址，例如 `http://ai.local:8080`。留空时，mDNS 开启则回退到 `http://{mdns.hostname}:{port}`，否则回退到监听地址 `http://{bind_interface}:{port}`（`0.0.0.0` 按 `localhost` 处理）。回环或通配地址不会用作点击链接，所以默认配置（`127.0.0.1`、mDNS 关闭）下 Bark 推送不带链接 |
| `ios_a2hs_hint_dismissed` | boolean | `false`  | iOS「安装到桌面」引导横幅的服务端永久关闭状态（R707）。用户点击横幅叉号时经 `POST /api/system/ios-a2hs-dismiss` 自动写为 `true`——之所以存服务端，是因为快捷指令「显示网页」WebView 的 localStorage 跨会话不持久。想重新显示横幅可手动改回 `false`。 |

### `network_security`（网络安全）

控制 Web UI 绑定网卡与访问控制。

| 配置项                   | 类型     | 默认值      | 说明                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| ------------------------ | -------- | ----------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `bind_interface`         | string   | `127.0.0.1` | `127.0.0.1`（默认）：仅本机。`0.0.0.0`：所有接口，手机或别的电脑要访问就要用它（见 [iPhone 推荐用法](#iphone-推荐用法快捷指令--bark)）                                                                                                                                                                                                                                                                                                                                                                                     |
| `allowed_networks`       | string[] | （见模板）  | CIDR 白名单                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| `blocked_ips`            | string[] | `[]`        | IP 黑名单                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| `trusted_hosts`          | string[] | `[]`        | 额外允许的 HTTP `Host` 头具体值。默认会自动信任 loopback、具体 `bind_interface`、`mdns.hostname`、以及 `web_ui.external_base_url` 的主机名。仅当反向代理、自定义 DNS、隧道域名或 VS Code 自定义 `serverUrl` 使用其它主机名时才需要追加。通配符/后缀模式（如 `*.example.com` 或 `.example.com`）会被忽略。不要填写 `0.0.0.0` 或 `::`；它们是监听地址，不是请求 Host。                                                                                                                                    |
| `trusted_proxy_hops`     | integer  | `1`         | 访客和 Web UI 之间有几层反向代理（`0`–`8`）。只有来自 Web UI 所在机器的连接（同机反向代理）才会读取 `X-Forwarded-For`；客户端是从右数这么多项的那个地址，因为每一层代理把它看到的地址追加在右边，更左边的都是访客自己写的。`1`：一层代理（如 nginx）；`2`：CDN → nginx → Web UI；`0`：不信任这个头（经本机代理来的请求都按 `127.0.0.1` 算）。访问控制和限流用的是同一个地址。不是 0 到 8 的整数一律按 `1` 处理并打 warning。详见[部署](deployment.zh-CN.md#反向代理后面的客户端地址)。                                                                                                                                                                       |
| `access_control_enabled` | boolean  | `true`      | 是否启用访问控制                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| `api_token`              | string   | `""`        | 可选 API token 认证（R189 / T4）。空串=未配置（仅 loopback 来源能调用敏感写入端点，与默认行为一致）。配置后 non-loopback 客户端可通过 `Authorization: Bearer <token>` 或 `X-API-Token: <token>` 头携带 token 调用 `POST /api/system/log-level` / `POST /api/system/open-config-file` 等写入端点。Loopback 来源始终通过——token 是**额外**通道，不是替代。“Loopback”指访问者本人的地址：同机反向代理后面看代理写在 `X-Forwarded-For` 里的那一项，经代理来的远程访问者不算（见[部署](deployment.zh-CN.md#反向代理后面的客户端地址)）。最少 16 字符（短于此长度静默视作未配置并打 warning）。生成方式：`python -c "import secrets; print(secrets.token_urlsafe(32))"` |
| `api_token_rotated_at`   | string   | `""`        | R199 / Cycle 7。上次 `POST /api/system/rotate-api-token` 调用的 ISO-8601 UTC 时间戳。由 rotation 端点**自动**写入；`GET /api/system/api-token-info` 读取后计算「token age」用于 dashboard alert（NIST SP 800-63B 建议 30-90 天轮换）。空串 = 从未轮换。**禁止手动编辑**——这是 rotation 端点的 owned field。非法格式（不是 ISO-8601、或缺少 `Z`/`+00:00` 后缀）会被静默丢弃并打 warning。                                                                                               |

**写错类型的值**不会让整个文件作废：只有那一项退回安全的值，日志里有一条 `WARNING`；这一段的其他项和文件里的其他段照常读取（`blocked_ips` 是例外，见下）。`allowed_networks = "192.168.1.0/24"`（字符串，不是列表）只放行本机回环，不会回到默认的内网网段；列表里不是字符串、不是合法网段的条目会被丢掉，一个都不剩时同样只放行本机回环。文件完全解析不了（TOML 语法错误、同一个键写了两次、不是 UTF-8）、或 JSON 里 `allowed_networks` / `blocked_ips` 定义了两次，仍然整个文件按无效处理（其他段启动时用默认值，编辑之后沿用上一份设置），并且不会被覆盖。`network_security` 不会因为读不出来的文件而放开，不管是什么原因（没有读取权限也算）；`network_security` 写成不是表的东西（字符串、数字、数组、表的数组）也一样处理（文件里的其他段照常读取）：服务运行中，已经生效的设置继续生效，直到文件修好，所以黑名单不会被忘掉；启动时就没有上一份设置，则只监听 `127.0.0.1`、只放行本机回环（默认值还会放行内网网段），日志里一条 `ERROR` 写明文件路径（整段不是表时还写明写的是什么类型，不写内容）。`blocked_ips` 不是列表、或有不是 IP 地址也不是网段的条目时同样处理，因为条目被丢掉，那个地址就不再被拦住；这时 `ERROR` 写明是 `blocked_ips`、第几项读不懂，不写内容。文件修好之后，访问规则几秒内自动恢复，监听地址在下次启动时恢复。文件不存在或是空的，表示没有配置过，用默认值：只监听 `127.0.0.1`，手机要访问得自己把 `bind_interface` 改成 `0.0.0.0`。

**Host 选择规则**：

- Web UI 监听的地址：设置了环境变量 `AI_INTERVENTION_AGENT_WEB_UI_HOST` 就用它，否则用 `network_security.bind_interface`（默认 `127.0.0.1`：只有本机能访问；手机或别的电脑要访问，改成 `0.0.0.0` 或某个局域网地址）。`web_ui.host` 只是没有 `bind_interface` 时的回退；合并过默认值的配置里 `bind_interface` 总是存在，所以只改 `web_ui.host` **不会**改变监听地址（`web_ui.host = "0.0.0.0"` 不会让 Web UI 对网络开放，要用 `network_security.bind_interface = "0.0.0.0"`）。早先版本生成的 `config.toml` 里写着 `bind_interface = "0.0.0.0"`，不改这一行就仍然监听所有网卡。
- HTTP `Host` 校验与 IP 白名单是两层不同边界：`trusted_hosts` 描述浏览器/代理可以使用哪些主机名，`allowed_networks` 描述哪些客户端来源网段可以访问。
- 默认允许 `localhost`、`127.0.0.1`、`[::1]`、`mdns.hostname`（默认 `ai.local`）、配置的具体 bind host/IP，以及 `web_ui.external_base_url` 中的主机名。
- 浏览器发来的写请求还要单独核对是不是 Web UI 自己的来源，与上面的 `Host` 和 IP 检查互不相干：会改状态的请求（所有 `POST` / `PUT` / `PATCH` / `DELETE`，加上 `GET /api/feedback`）在浏览器声明是另一个页面发起时，会返回 `403 cross_origin_write_blocked`。放行：浏览器自己的 `Sec-Fetch-Site: same-origin`；既没有 `Origin` 也没有 `Sec-Fetch-Site` 的客户端（MCP 服务、`curl`、脚本、VS Code 扩展宿主）；`Origin` 与 `Host` 是同一个主机和端口、页面自己的 `localhost` / `127.0.0.1` 来源、VS Code webview，或 `web_ui.external_base_url` 的来源。放在改写 `Host` 的纯 HTTP 反向代理（nginx 默认）后面时，把 `web_ui.external_base_url` 设成你在浏览器里打开的地址，或者让代理把原始 `Host` 传下去并写进 `trusted_hosts`（见 [故障排查 §19](troubleshooting.zh-CN.md#19-web-ui-里的按钮没反应浏览器里看到-403-cross_origin_write_blocked)）。

### `mdns`（mDNS / 局域网服务发现）

用于通过 `ai.local` 访问，并让局域网工具发现服务（DNS-SD / `_http._tcp.local`）。

| 配置项         | 类型             | 默认值                  | 说明                                                          |
| -------------- | ---------------- | ----------------------- | ------------------------------------------------------------- |
| `enabled`      | boolean / string | `"auto"`                | `true` 强制启用；`false` 强制禁用；`"auto"`（默认）= 自动检测 |
| `hostname`     | string           | `ai.local`              | mDNS 主机名（浏览器可直接访问 `http://ai.local:8080`）        |
| `service_name` | string           | `AI Intervention Agent` | DNS-SD 服务实例名（用于服务发现列表展示）                     |

**默认启用策略**：

- 当实际监听地址（`bind_interface`）不是 `127.0.0.1` / `localhost` / `::1` 时，自动启用。
- 默认的 `bind_interface` 是 `127.0.0.1`，所以改成局域网地址之前 mDNS 不会发布。

**IP 自动探测策略**：

- 会优先选择“看起来是物理网卡”的 IPv4 地址，并尽量避开常见容器网卡与 VPN/隧道接口（如 `docker0`、`br-*`、`*tun*`、`tailscale*` 等）。
- 若你希望固定发布某个 IP，可将 `network_security.bind_interface` 设为该具体 IP（而不是 `0.0.0.0`）。

**冲突策略**：

- 若 `hostname` 发生冲突，会在启动时**报错并提示修改配置**，但不会阻断 Web UI 启动（仍可用 IP/localhost 访问）。

**安全说明**：

- mDNS 仅用于“发现/解析”，不会绕过 `allowed_networks` / `access_control_enabled` 等访问控制。

### `feedback`（反馈/超时）

控制等待时间、自动重调提示语、反馈输入框 `/` 选择器扫描的 skill 目录，以及提示词里本地图片的读取范围。

| 配置项                  | 类型     | 默认值                                     | 说明                                                                                                                                    |
| ----------------------- | -------- | ------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------- |
| `backend_max_wait`      | number   | `600`                                      | 后端最大等待（秒），范围 `[10, 7200]`；只限制第一次等待，见下面的超时规则                                                               |
| `frontend_countdown`    | number   | `240`                                      | 前端自动重调倒计时（秒），范围 `[10, 3600]`；`0`（或任意非正整数）禁用                                                                  |
| `resubmit_prompt`       | string   | `"请立即调用 interactive_feedback 工具"`   | 错误/超时返回的引导语                                                                                                                   |
| `resubmit_followups`    | string[] | `[]`                                       | 连续第 2、3…轮没人回答时 AI 读到的句子；第 1 轮是 `resubmit_prompt`（见下文）。`[]` = 每一轮都是 `resubmit_prompt`                      |
| `resubmit_mode`         | string   | `"escalate"`                               | `"escalate"` = 依次用完后一直用最后一句；`"rotate"` = `resubmit_prompt` 和后续句子轮流                                                  |
| `prompt_suffix`         | string   | `"\n请积极调用 interactive_feedback 工具"` | 追加到用户反馈末尾的提示语。开头的 `\n` 是 TOML 转义的换行符；原样复制到 `config.toml` 即可（加载时 TOML 解析器会把它还原成真实换行）。 |
| `prompt_suffix_presets` | table[]  | `[]`                                      | 任务的 `loop_phase` / `header_label` 符合条件时换一个后缀（表的列表，见下文）                               |
| `skill_dirs`            | string[] | `["auto"]`                                 | 反馈输入框 `/` 选择器扫描的目录（见下文）；`"auto"` = 常见位置，`[]` 关闭选择器                                                         |
| `local_image_dirs`      | string[] | `["auto"]`                                 | 提示词里的本地图片可以从哪些目录读取（见下文）；`"auto"` = MCP 客户端声明的工作区目录 + 系统临时目录，`[]` 关闭该功能                   |

**超时规则**：

当 `frontend_countdown <= 0`：

`后端等待 = max(backend_max_wait, 260)`

否则：

`后端等待 = min(max(前端倒计时 + 40, 260), backend_max_wait)`

两种情况下后端最终都至少等待 260 秒，所以小于 260 的 `backend_max_wait` 按 260 处理（该键仍接受 `[10, 7200]`）。这个下限是有意的：过小的超时会在用户来得及回答之前就结束任务（见 [troubleshooting.zh-CN.md](troubleshooting.zh-CN.md)）。

`后端等待` 只是第一次等待。它结束时，服务端会询问 Web UI：这个任务自己的倒计时是否还有剩余。倒计时比 `后端等待` 长，或者被输入、延长拉长了，就还有剩余。这时服务端继续等到倒计时结束再加 40 秒，每次到时再询问一次，最多 50 次。所以 `frontend_countdown = 1800`、`backend_max_wait = 600` 时，调用大约在 1840 秒后结束，而不是 600 秒：只有倒计时已关闭，或到那时已经走完，`backend_max_wait` 才是硬上限。你在输入框里打字时（最近 10 秒内有按键），网页和 VS Code 面板会在剩余不超过 15 秒时把倒计时延长 60 秒，归零时也先停住、不提交；每个问题最多这样延长 30 次，不占 3 次手动延长，用完后倒计时会提交已输入的内容。任务在你打字时结束的话，网页和 VS Code 面板会保留这段文字，并在输入框上方提供恢复。通过 API 冻结的任务（`POST /api/tasks/<id>/freeze`；两个前端都不显示对应的按钮）已经没有倒计时，所以和其他任务一样在 `后端等待` 到点时结束：冻结只是让页面不再自动提交，并不会让服务端不再放弃。

调用等待期间，MCP 服务端每 20 秒发送一次进度通知（`progress` 是已等待的秒数，不带总量）。收到进度就重置空闲超时的客户端（例如默认空闲超时为 120 秒的 Cursor IDE）因此会一直等到后端等待结束，而不是以 `MCP error -32001: Request timed out` 失败。Cursor 的命令行 agent 和它的 `agent acp` 模式不会因为进度而重置：它们的工具调用超时固定为 60 秒，所以等人回答的问题在那里大约一分钟后就会失败，不管上面的数值是多少（见 [troubleshooting.zh-CN.md](troubleshooting.zh-CN.md#20-调用在大约两分钟后以-mcp-error--32001-request-timed-out-结束)）。

**提示语自动切换（`resubmit_followups`、`resubmit_mode`、`prompt_suffix_presets`）**：

循环里的两句话——没人回答时 AI 读到的那句，和追加在每个回答后面的那句——原来各是一个固定字符串，现在都可以变。

- **没人回答时 AI 读到哪一句。** MCP 服务器数连续没人回答的轮数：等待超时、任务丢了，或者页面 / VS Code 面板的倒计时只带着 `resubmit_prompt` 代答。第 1 轮说 `resubmit_prompt`，第 2 轮说 `resubmit_followups` 的第一句，依此类推。`"escalate"`（默认）用完列表后一直说最后一句；`"rotate"` 让列表和 `resubmit_prompt` 轮流说。人的回答（写的字、和推荐不同的勾选、图片）会让计数从头开始。计数在每个 MCP 服务器进程里各自保存，一个进程就是一个 AI 会话，进程重启后重新数。没有 `resubmit_followups`（默认）时每一轮都说 `resubmit_prompt`，和以前一样。
- **按任务换后缀。** `prompt_suffix_presets` 的每一项有 `phase`（和任务的 `loop_phase` 比）、`label`（和它的 `header_label` 比）和 `suffix`。从上到下第一个条件都符合的项，用它的 `suffix` 代替这次回答的 `prompt_suffix`。没写的条件不限，`suffix` 为空串表示不加后缀，没有项符合就用 `prompt_suffix`。比较时不分大小写、忽略首尾空白，只比到任务保留的长度（`loop_phase` 32 个字符，`header_label` 16 个）。
- 句子和项各最多 20 个，每个最多 100000 个字符。空白的后续句子、`phase`、`label`、`suffix` 全空的项会被丢掉。
- **在页面里编辑。** Web UI 的设置页在“反馈”分组里有这三项，分成两个折叠区：名为“后续提示语”的折叠区（模式和句子列表），和名为“按任务类型换后缀”的折叠区（每条规则有 `phase`、`label`、`suffix` 三个框）。每一行有自己的上移、下移和删除按钮，列表和旁边的输入框一样自动保存。保存的内容写进 `config.toml` 时和手写的一样：表的列表又变回 `[[feedback.prompt_suffix_presets]]` 表，清空的列表会把这些表拿掉。VS Code 扩展的设置面板在“反馈”分组里有同样的两个折叠区，输入框和检查都一样。路由 `POST /api/update-feedback-config` 接受这三个键；读不出来的值（不是字符串列表的句子列表、既不是 `escalate` 也不是 `rotate` 的模式）返回 `400 invalid_value` 并给出键名，什么都不会保存。
- 表的列表可以像下面这样写成行内形式，也可以写成 `[[feedback.prompt_suffix_presets]]` 表。同一个键在文件里只能用其中一种，所以加表之前先删掉 `prompt_suffix_presets = []` 这一行。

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

**`/` 选择器（`skill_dirs`）**：

在反馈输入框的行首（或空格之后）输入 `/`，会弹出运行 Web UI 的这台机器上已安装的 agent skill 与命令列表；选中后插入 `/<名称> `。

- `"auto"` 依次展开为工作目录下的 `.cursor/skills`、`.agents/skills`、`.claude/skills`、`.codex/skills`、`.cursor/commands`、`.claude/commands`，以及 `~/.cursor/skills`、`~/.cursor/skills-cursor`、`~/.agents/skills`、`~/.claude/skills`、`~/.codex/skills`、`~/.cursor/commands`、`~/.claude/commands`、`~/.codex/prompts`。两个条目重名时，靠前的生效。
- 其他条目视为目录：展开 `~`，相对路径按工作目录解析，不存在的目录会被忽略。名为 `commands` 或 `prompts` 的目录按命令读取（其顶层 `*.md` 文件）；其余目录按 skill 读取（含 YAML 头信息的 `SKILL.md` 所在文件夹，支持嵌套，最多四层）。
- skill 以 `/<名称>` 插入。名称不是单个词时（例如本地化的显示名），改用 `description` 中 `触发名:` 或 `trigger name:` 之后的词，其次是文件夹名。
- 不会出现在选择器中的：没有头信息的 `SKILL.md`，以及 `user-invocable: false` 的 skill。
- 只有名称、描述和简短的来源标签会发给浏览器，不包含文件内容或绝对路径。结果缓存 30 秒，最多 1000 条。
- `skill_dirs = []` 关闭选择器。修改 `config.toml` 后无需重启 Web UI。

**本地图片（`local_image_dirs`）**：

在 `interactive_feedback` 的 `message` 里写 Markdown 图片，目标是运行 agent 的这台机器上的文件，例如 `![图表](/work/proj/out/chart.png)`、`![截图](docs/shot.png)`、`![x](~/Pictures/x.png)`、`<img src="shot.png">` 或 `file:` URL，Web UI（以及 VS Code 面板）就会把图片显示出来。

- 读取文件的是和文件在同一台机器上的 MCP 服务，它把图片字节随任务一起发送；Web UI 自己从不按路径打开文件。远程（`https:`）、`data:` 和 `#锚点` 目标保持原样，围栏代码块和行内代码里的内容也不处理。
- `<img src="…">` 标签的读取方式相同，随后消息里会用一张 Markdown 图片取代它，只保留标签的 `alt` 文本（`width`、`height`、`style` 等其他属性会被丢弃）：消息里的原始 HTML 只按文字显示，从不执行。
- `"auto"` = MCP 客户端声明的工作区目录（MCP `roots`；客户端没有声明时，取工作目录，但工作目录是文件系统根或你的主目录时不取）加上系统临时目录（`/tmp`、`$TMPDIR`）。其他条目视为目录：展开 `~`，相对路径按工作目录解析，不存在的目录会被忽略。文件系统根（`/`、`C:\`）永远不会被允许。
- roots 经由 MCP 会话传递，而无会话的 `2026-07-28` 协议没有会话（并且弃用了 roots），所以协商到该协议的客户端无法被询问，只能回退到工作目录和临时目录。这时请自己写明项目目录，例如 `local_image_dirs = ["auto", "~/work"]`。
- 路径先解析再检查：`..` 和指向允许目录之外的符号链接会被拒绝，UNC（`\\server\share`）和远程 `file://host/` 路径同样会被拒绝。
- 只显示扩展名与文件头一致的 png、jpg/jpeg、gif、webp、bmp、avif（拒绝 SVG）。每条提示词最多 8 张，单张不超过 8 MB，合计不超过 16 MB。
- 无法显示的引用会被替换成一行说明原因的文字，例如 `🖼️ (image not shown: outside the allowed folders) /etc/x.png`；不会通知 agent。
- 图片只保存在 Web UI 的内存里，不会写入磁盘，所以 Web UI 重启后恢复的任务里图片会显示为缺失。
- `local_image_dirs = []` 关闭该功能（引用保持原样）。修改 `config.toml` 后，下一次工具调用即生效。

## 最小示例

```toml
[web_ui]
port = 8080

[feedback]
frontend_countdown = 240
```

## iPhone 推荐用法：快捷指令 + Bark

手机要先能访问到这台电脑。Web UI 默认只监听 `127.0.0.1`，只有本机打得开：在 `config.toml` 里把 `network_security.bind_interface` 设成 `"0.0.0.0"`（或这台电脑的局域网地址），再重启 MCP 服务。默认的 `allowed_networks` 已经放行内网网段；设置之前请先看[示例：SSH 远程绑定](#示例ssh-远程绑定到非默认端口)下面的安全提示。

手机上最顺手的打开方式是把 Web UI 包进一个快捷指令（Shortcuts），
再让 [Bark](https://github.com/Finb/Bark) 通知点击后直接启动它——
免地址栏、免安装、原生 App 般的体验：

1. 打开 iPhone 自带的「快捷指令」（Shortcuts）App。
2. 点击右上角 **+** 新建一个快捷指令，顶部命名为 `ai intervention agent`。
3. 添加第一个动作：搜索 **URL**，填入你的 Web UI 地址（例如 `http://ai.local:8080`）。
4. 添加第二个动作：搜索 **显示网页**（旧版本叫「显示网页视图」），它会自动连接上一步的 URL。

然后在 `config.toml` 的 `[notification]` 段启用 Bark，并把点击行为指向这个快捷指令：

```toml
[notification]
bark_enabled = true
bark_url = "https://api.day.app/push"   # 或自建 Bark 服务器地址
bark_device_key = "你的设备密钥"
bark_action = "url"
# 点击 Bark 通知 → 启动快捷指令 →「显示网页」打开 Web UI
bark_url_template = "shortcuts://run-shortcut?name=ai%20intervention%20agent"
```

> `bark_url_template` 接受任意 `scheme://` 深链（不限于 http/https）；
> 快捷指令名称含空格时需 URL 编码（空格 → `%20`）。若想点击通知直接用
> 浏览器打开对应任务页，保持默认值 `{base_url}/?task_id={task_id}` 即可。
>
> 占位符只有 `{task_id}`、`{event_id}`、`{base_url}`；其他 `{名称}` 会原样留在 URL 里。模板无法渲染时（花括号没有配对、`{task.id}`、`{task_id[abc]}` 这类写法），推送照常发出，只是不带点击链接，日志里有一条指明该模板的警告。
