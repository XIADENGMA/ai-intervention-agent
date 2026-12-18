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
| 4   | `UVX_PROJECT` 环境变量（旧）                 | 强制 **user**    | 任意非空值。这是 Python 版本留下的变量，二进制文件仍然认它 |
| 5   | 二进制文件位于 Python 工具目录                | **user**         | 二进制文件的路径含 `site-packages` 或 `dist-packages` 目录，位于 `UV_TOOL_DIR`、`UV_CACHE_DIR`、`UV_PYTHON_INSTALL_DIR`、`PIPX_HOME` 或 `PIPX_LOCAL_VENVS` 之下，或含 `/uv/tools/`、`/pipx/venvs/`、`/uvx/`、`/.cache/uv/builds-`。Python 版本需要这条规则；`cargo install` 装出来的二进制文件不会命中 |
| 6   | 源码 checkout 启发式                         | **dev**          | 二进制文件的某个上级目录同时有 `Cargo.toml` 和 `config.toml.default`（`target/release/ai-intervention-agent` 的话就是仓库根目录），**且**当前 shell `cwd` 在该目录内 |
| 7   | 默认                                         | **user**（安全） | 其他情况：永远不会在陌生人的 `cwd` 写入 `config.toml`                                                                                                    |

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

第 4 行和第 5 行是给 Python 版本的旧安装留的。`cargo install` 放进 `~/.cargo/bin` 的二进制文件
两行都不命中，也不在任何 checkout 里，所以按第 7 行处理。

#### user 模式（已安装的二进制文件，推荐给普通用户）

- **只使用**「用户配置目录」中的全局配置。
- 若文件不存在，会用编进二进制文件的默认模板（即 `config.toml.default` 的内容）创建，权限为 `0600`。
- 不需要设置任何环境变量。

#### 开发模式（从源码 checkout 运行）

dev 模式内部优先级顺序：

1. 当前目录 `./config.toml`
2. 当前目录 `./config.jsonc`（向后兼容，自动迁移）
3. 当前目录 `./config.json`（向后兼容，自动迁移）
4. 用户配置目录（同上优先级）
5. 都不存在时，会在用户配置目录创建 `config.toml`

> 提示（避免“改了配置但不生效”的误解）
> Web UI 的「设置 → 通用」会在 **配置文件** 一行显示**当前进程实际读取的配置文件路径**。
> 如果你希望在开发模式下也强制使用某一份全局配置，请用环境变量指定具体文件路径，例如：
>
> - Linux：`AI_INTERVENTION_AGENT_CONFIG_FILE=~/.config/ai-intervention-agent/config.toml`
> - macOS：`AI_INTERVENTION_AGENT_CONFIG_FILE=~/Library/Application Support/ai-intervention-agent/config.toml`
> - Windows：`AI_INTERVENTION_AGENT_CONFIG_FILE=%LOCALAPPDATA%\ai-intervention-agent\ai-intervention-agent\config.toml`

> 提示（避免“我改了 config.jsonc 但没生效”）
> 同一目录如果同时存在 `config.toml` 和 `config.jsonc`（或 `config.json`），TOML 优先；
> 程序启动时会打印 `WARNING`，列出被忽略的旧格式文件。迁移完成后请删除或重命名旧文件。

### 修改何时生效

MCP 服务端和它启动的 Web UI 各自每 2 秒检查一次配置文件的修改时间，所以大多数修改
无需重启就会作用到正在运行的安装上；少数设置只在进程启动时读取一次。

| 设置                                                                                                                         | 何时生效                                                                                                                            |
| ---------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------- |
| `notification.*`（`notification.debug` 除外）                                                                                | Web UI：约 2 秒内。已经打开的页面只弹出提示，刷新后才用新值。MCP 服务端：每次反馈请求之前                                                                                     |
| `feedback.*`                                                                                                                 | MCP 服务端：每次反馈请求。Web UI：使用默认倒计时的未完成任务在页面加载后约 2 秒内跟随 `frontend_countdown`                          |
| `web_ui.language`                                                                                                            | 约 2 秒内。已经打开的 Web UI 页面只弹出提示，刷新后才换语言；VS Code 面板自己切换                                                    |
| `web_ui.http_request_timeout`、`http_max_retries`                                                                            | MCP 服务端：HTTP 客户端会重建，下一次请求使用新值                                                                                   |
| `web_ui.replace_older_web_ui`                                                                                                | MCP 服务端：下一次反馈请求就用新值                                                                                                  |
| `network_security.allowed_networks`、`blocked_ips`、`access_control_enabled`、`trusted_proxy_hops`、`api_token`              | 正在运行的 Web UI 约 2 秒内应用新规则                                                                                               |
| `web_ui.external_base_url`                                                                                                             | 通知里的链接无需重启即可跟随文件。Web UI 接受哪些主机名只在启动时读一次：为反向代理设置它之后，请重启 MCP 服务端                    |
| `web_ui.port`、`network_security.bind_interface`、`network_security.trusted_hosts`、`mdns.*`、`web_ui.log_level`、`notification.debug` | 进程启动时读取一次：请重启 MCP 服务端                                                                                               |

重启 MCP 服务端会停止它启动的 Web UI，下一次反馈请求会用新值再启动一个。如果有 Web UI
在它的 MCP 服务端之后还活着（服务端是被杀掉而不是正常停止的），它会继续使用旧值和旧端口：
把它也停掉，参见 [故障排查 第 1 条](troubleshooting.zh-CN.md#1-web-ui-启动失败端口被占用)。

在 Web UI 或接口里改设置时，程序会写回文件。进程退出时只写还没来得及保存的修改，没有改动就不碰文件。能保留排版时，会保留你的注释和段顺序，点分键和内联表也尽量保留。如果保留排版会改变含义（例如一个内联表后面跟着另一段的点分键），程序会不带注释地重写整个文件并打 `WARNING`；这样重写后读回来仍与当前设置对不上的话，就什么也不写。Web UI 保存有约 3 秒防抖：期间如果你手改了文件，以手改为准，待保存的界面修改会被丢弃并打 `WARNING`。`network_security`（API 令牌、访问规则）的修改立即写入，写在当时的文件内容之上。

### 环境变量覆盖

为方便 Docker、systemd 等「难以直接修改 `config.toml`」的运行场景，
以下 env vars 会覆盖对应的 `config.toml` 值，进程运行期间一直有效。
MCP 服务端每次构建 Web UI 设置时都会读取它们，`ai-intervention-agent --print-config` 会显示结果。

| 环境变量                                | 覆盖项            | 类型 / 范围             | 说明                                                                |
| --------------------------------------- | ----------------- | ----------------------- | ------------------------------------------------------------------- |
| `AI_INTERVENTION_AGENT_WEB_UI_HOST`     | `network_security.bind_interface` | string  | Web UI 监听的地址。典型值：`127.0.0.1`（回环地址，只有本机能访问）/ `0.0.0.0`（局域网 / SSH 远程访问） |
| `AI_INTERVENTION_AGENT_WEB_UI_PORT`     | `web_ui.port`     | int，`[1, 65535]`       | 越界或不是数字时记 WARNING 并忽略，服务端继续用 `config.toml` 里的值 |
| `AI_INTERVENTION_AGENT_WEB_UI_LANGUAGE` | `web_ui.language` | `auto` / `en` / `zh-CN` / `zh-TW` | MCP 服务端发出的推送标题所用的语言。Web UI 页面不读这个变量：页面语言取 `config.toml` 里的 `web_ui.language` |

只有 MCP 服务端会读这三个变量，它把主机和端口传给它启动的 Web UI。你手动用 `ai-intervention-agent web`
启动的 Web UI，主机和端口取自它自己的参数，会忽略这些变量（见 [`deployment.zh-CN.md`](deployment.zh-CN.md)）。

环境变量写错不会让服务起不来：

- 端口不是 `[1, 65535]` 内的整数：记 `WARNING` 并忽略，保留 `config.toml` 的值。
- 语言不在支持列表里：记 `WARNING` 并回退到 `auto`，不会用 `config.toml` 的值。
- 监听地址不做检查：空白会被忽略，其他文字照原样使用。

`WARNING` 行写到 stderr，你可以在日志里查笔误。

#### 示例：SSH 远程绑定到非默认端口

```bash
export AI_INTERVENTION_AGENT_WEB_UI_HOST=0.0.0.0
export AI_INTERVENTION_AGENT_WEB_UI_PORT=18080
ai-intervention-agent
```

> **安全提示：绑定到回环地址以外的地址时。** 把 `AI_INTERVENTION_AGENT_WEB_UI_HOST`
> 设为 `0.0.0.0`（或 `127.0.0.1` 以外的任何地址），同一网络里的其他机器都能连到
> `/api/get-notification-config` 这类接口。它们的响应里有私密凭证，例如
> `notification.bark_device_key`。[令牌墙](#令牌墙)守着它们：不在本机的客户端要先出示
> `network_security.api_token`，否则收到 `401`。绑定到回环地址以外时：
>
> 1. 设置 `network_security.api_token`。没有 token 时，令牌墙会拒绝除本机外的所有客户端。
> 2. 在 `config.toml` 里把 `network_security.allowed_networks` 设为你信任的最小网段
>    （例如 `["192.168.1.0/24"]`）。默认网段（回环地址，加私有网段 `192.168.0.0/16`、
>    `10.0.0.0/8`、`172.16.0.0/12`）**不会**被环境变量 `*_WEB_UI_HOST` 改掉：两者是
>    各自独立的两层。
> 3. 优先用 SSH 隧道（`ssh -L 18080:127.0.0.1:18080`），不要直接绑定 `0.0.0.0`。
>    从远程机器访问时用起来一样，端口却完全不对外暴露。
> 4. 页面和 token 走的是明文 HTTP，同一网络里的机器读得到它们。请用你信任的网络，
>    或者在前面放 TLS（见 [deployment.zh-CN.md](deployment.zh-CN.md)）。
> 5. `ai-intervention-agent --print-config` 会隐藏敏感值，运行中的 HTTP API 不会：
>    通过令牌墙的客户端读得到它们。API 不隐藏是有意的：设置页要读回已保存的值。

#### 示例：容器里发布端口

容器发布的端口，是经过容器自己的网络地址到达 Web UI 的，不走回环地址，所以默认的 `127.0.0.1` 从容器外面什么也连不上。要在容器里设置监听地址，并且只在宿主机的回环地址上发布端口（本项目没有提供容器镜像；下面的命令只是说明要紧的两个设置）：

```bash
docker run -e AI_INTERVENTION_AGENT_WEB_UI_HOST=0.0.0.0 -p 127.0.0.1:8080:8080 <your-image>
```

`config.toml` 里写 `bind_interface = "0.0.0.0"` 效果一样（默认值只在没写这个键时才起作用）。不要用不带地址的 `-p 8080:8080` 发布：Docker 会在宿主机的所有地址上打开这个端口，只有令牌墙挡着访问者。取决于容器运行时和网络模式，Web UI 看到的连接来源地址可能是容器网络的网关，而不是访问者本人的地址，这时 `allowed_networks` 和 `blocked_ips` 分不出谁是谁。要从另一台机器访问，用 SSH 隧道连到宿主机的回环端口，或者在宿主机上放一个把访问者地址传过来的反向代理（见 [deployment.zh-CN.md](deployment.zh-CN.md)）。

网关不是本机，所以[令牌墙](#令牌墙)对每次访问都要 `network_security.api_token`，你自己的访问也一样。请在容器的 `config.toml` 里设好它；也可以在容器里发一个调用来生成，因为这个路由只应答 Web UI 所在电脑上的调用者：`docker exec <container> curl -X POST http://127.0.0.1:8080/api/system/rotate-api-token`。

#### 验证当前生效的配置

两条命令能看到当前的配置：

```bash
# 本地 CLI：把合并后的配置和生效的环境变量覆盖输出成 JSON
ai-intervention-agent --print-config | jq

# 运行中的进程：health 端点给出配置文件的路径，以及已设置的环境变量覆盖
curl -s http://127.0.0.1:8080/api/system/health | jq '{config_file_path, web_ui_env_overrides}'
```

`--print-config` 不输出 `network_security` 段（敏感），输出的是**合并后**的值：
`config.toml` 加上环境变量覆盖，也就是 MCP 服务端下次启动时用的值。输出里的
`web_ui.host` 是下次启动时监听的地址（`network_security.bind_interface`，设了环境变量时
则是环境变量的值），不是文件里的 `host` 键。health
端点不返回合并后的值，只返回配置文件的位置（`config_file_path`），以及已设置的
三个 `AI_INTERVENTION_AGENT_WEB_UI_*` 环境变量和它们的原文（`web_ui_env_overrides`）。
被拒绝的环境变量（例如端口不是数字）也会出现在那里；日志里的 `WARNING` 会说明它被忽略了。
这两个字段和 `build`（git 提交号）说的都是这台电脑本身，所以 health 端点只给本机的访问者，
或出示 API token 的访问者；其他访问者拿到的是 `null`，答案的其余部分（`status`、`checks`）
对所有人一样。

要接入 **Prometheus / Grafana / Datadog OpenMetrics**，请抓取 `/api/system/metrics`。
它按 Prometheus 0.0.4 的文本格式（exposition format）返回指标：

```yaml
# prometheus.yml
scrape_configs:
  - job_name: ai-intervention-agent
    metrics_path: /api/system/metrics
    static_configs:
      - targets: ["localhost:8080"]
    scrape_interval: 15s
```

指标以 `aiia_*` 为前缀；探测失败只少对应行，HTTP 仍返回 200。

Web UI 监听的地址不只是本机时，另一台电脑上的采集器要出示 token（[令牌墙](#令牌墙)）。在采集任务里加 `authorization: {type: Bearer, credentials: <api_token>}`。`/api/system/health` 保持开放。

#### 其他 env vars（已在别处文档化）

- `AI_INTERVENTION_AGENT_LOG_LEVEL`：覆盖 `web_ui.log_level`，对 MCP 服务端和
  Web UI 进程都生效（各自在启动时读取一次）。VS Code 扩展用户改 VS Code 设置里的
  `ai-intervention-agent.logLevel`。
- `AI_INTERVENTION_AGENT_OPEN_WITH`：决定 **用编辑器打开配置文件** 按钮调用的
  编辑器，详见 [`docs/troubleshooting.zh-CN.md`](troubleshooting.zh-CN.md)。
- 路径探测类环境变量（`AI_INTERVENTION_AGENT_CONFIG_FILE`、`*_DEV_MODE`、
  `*_USER_MODE`、`UVX_PROJECT`），详见上面的查找顺序表格。

#### 运维 / 调试环境变量

- `AIIA_SSE_SCHEMA_VALIDATE`：按数据格式检查每一条 SSE 事件。进程启动时只读一次
  （Twelve-Factor 的做法：要改就在启动前改）。取值：`off`（默认，不做额外工作）、
  `warn`（每个违规记一条 `WARNING`，并把计数器 `schema_violation_total` 加 1）、
  `strict`（同 `warn`，但按 `ERROR` 记，方便按它设告警）。任何模式下事件都照常发送、
  发送不等结果（fire-and-forget），也不会抛错。无效值回退到 `off`，启动时记一条 `WARNING`。
  计数器：`/api/system/sse-stats` 返回里的 `schema_violation_total`，以及
  `/api/system/metrics` 里的 `aiia_sse_schema_violation_total`（关闭时不输出，即
  omit-when-off：用 `absent(aiia_sse_schema_violation_total)` 区分“关闭”与“开启但零违规”）。
  同一条事件里有多个错误字段，只计 1 次。
- `AI_AGENT_ENABLE_SWAGGER`：Python 版本里的开关，它会提供 Swagger UI。现在的 Web UI 没有交互式 API 文档，也没有
  OpenAPI 文档。无论变量开还是关，`GET /apidocs` 和 `GET /apidocs/` 都返回同一个固定页面。变量在
  **Web UI 进程启动时读一次**：`1`、`true`、`yes`、`on`（不区分大小写，忽略首尾空格）只会让启动日志多一条
  `WARNING`，说明这一点。
- `AIIA_BUILD_ID`：一段自由文本（提交哈希、CI 构建号），Web UI 把它作为 `build_id` 放在
  `GET /api/capabilities` 的返回里；没设置时为空字符串。没有别处读它。

### 自动迁移

找到 `config.jsonc` 或 `config.json` 时（通过搜索，或通过 `AI_INTERVENTION_AGENT_CONFIG_FILE` 指到的文件），会在同一目录迁移为 `config.toml`：原文件改名为 `*.bak`，注释按模板结构保留；`mdns.enabled: null` 转为 `mdns.enabled = "auto"`。调用方若给配置管理器传入明确路径（绝对路径，或带目录部分），则跳过迁移。

### 跨平台用户配置目录

- Linux：`~/.config/ai-intervention-agent/`
- macOS：`~/Library/Application Support/ai-intervention-agent/`
- Windows：`%LOCALAPPDATA%\ai-intervention-agent\ai-intervention-agent\`

> **macOS 上遗留的 `~/.config/` 路径。** 在 macOS 上，程序使用
> `~/Library/Application Support/ai-intervention-agent/`。旧版本可能在
> `~/.config/ai-intervention-agent/` 里留下文件。程序按下面几种情况处理：
>
> - 只有遗留文件：把它复制到标准路径，再把原文件改名为 `config.toml.migrated-<时间戳>`。
>   复制失败时，程序记一条 `WARNING`，附上手动移动文件的命令，本次运行继续用遗留文件。
> - 两处都有，内容相同：保留标准路径，把遗留文件改名为 `config.toml.migrated-<时间戳>`。
> - 两处都有，内容不同：使用标准路径并记一条 `WARNING`。程序不会合并两个文件，请自己检查遗留目录，
>   确认后删除。
> - 两个路径指向同一个文件（例如符号链接）：直接用这个文件，不复制也不改名。
>
> Linux 不受影响（那里 `~/.config/` 本来就是标准路径）。macOS 的标准路径不受 `XDG_CONFIG_HOME`
> 影响，所以它不会和遗留路径指向同一处。要用自定义的 macOS 位置，设置
> `AI_INTERVENTION_AGENT_CONFIG_FILE`。

### 文件权限

`config.toml` 里可能放着密钥（`notification.bark_device_key` 和 `network_security.api_token`），所以程序新建它时只给属主读写（`0600`），不看进程的 `umask`。程序写的其他可能带密钥或提示词正文的文件也一样：由旧的 `config.jsonc` / `config.json` 迁移出来的 `config.toml`、`backup_config()` 写出的备份（里面有 `api_token`）、`notification_inflight.json`（还没送达的通知的标题和正文）。

已存在的文件保持原权限。旧安装若是 `0644`/`0666`，在共享机器上执行
`chmod 600 config.toml`。备份与 `notification_inflight.json` 每次重写会收紧为 `0600`。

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

旧名只在新名缺失时生效；两者都有时，以新名为准。加载（或迁移 JSON）时，程序在内存里把旧值复制到新键，并记一条 `INFO`。
经设置页或 API 保存后，文件里会有补全的默认值；想让旧名再次生效，请删掉新键那一行。

加载时会校验取值，并把超出范围的值限制在允许范围内。读不出的值回退到该键的默认值并记 `WARNING`；同一段里的其他键仍然生效。

## 配置段说明

### `notification`（通知）

控制 Web/声音/系统通知/Bark 推送。

| 配置项                    | 类型    | 默认值                            | 说明                                                                                        |
| ------------------------- | ------- | --------------------------------- | ------------------------------------------------------------------------------------------- |
| `enabled`                 | boolean | `true`                            | 通知总开关                                                                                  |
| `debug`                   | boolean | `false`                           | 调试模式（对日志只影响通知模块的详细程度，不影响其他日志）。通知管理器启动时读取一次，修改后需重启 MCP 服务端。开着时，Bark 发送失败还会把错误详情写进事件的 metadata，这一条不用重启 |
| `web_enabled`             | boolean | `true`                            | 浏览器通知                                                                                  |
| `auto_request_permission` | boolean | `true`                            | 页面加载时自动请求通知权限                                                                  |
| `web_icon`                | string  | `"default"`                       | `"default"` 或自定义图标 URL                                                                |
| `web_timeout`             | number  | `5000`                            | Web 通知显示时长（毫秒），范围 `[1, 600000]`                                                |
| `system_enabled`          | boolean | `false`                           | 通过操作系统发的桌面通知；仅在开启时发送。系统拒绝一条通知时，会记一条错误日志，并在进程重启前一直关闭这个渠道。在 macOS 上，横幅以“终端”的名义发送，macOS 拒绝时不会报告：见 [排障 §4](troubleshooting.zh-CN.md) |
| `macos_native_enabled`    | boolean | `true`                            | macOS 通知横幅（由 VS Code 或 Cursor 扩展显示；服务端只保存这个开关）                                          |
| `sound_enabled`           | boolean | `true`                            | 声音通知                                                                                    |
| `sound_mute`              | boolean | `false`                           | 静音                                                                                        |
| `sound_file`              | string  | `"default"`                       | 声音文件 key/name（例如 `"default"`、`"deng"`）                                             |
| `sound_volume`            | number  | `80`                              | 范围 `[0, 100]`                                                                             |
| `mobile_optimized`        | boolean | `true`                            | 为旧配置保留，没有任何作用，设置页也不再显示                                                |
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

默认值不进请求。`config.toml` 单项无效则回退；REST 返回 `400`。Web UI 的 Bark 部分有名为“更多选项”的折叠区。VS Code 扩展的设置面板里有同样的折叠区（`critical` 才显示音量；测试不含 `bark_retract`）。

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
| `language`             | string  | `"auto"`    | 界面语言；`"auto"` 用浏览器或 VS Code 语言，可强制 `"en"` / `"zh-CN"` / `"zh-TW"`。推送标题同源；无浏览器时用系统显示语言，否则英文。服务端错误文案与页面语言一致。                                                                                                                                                  |
| `host`                 | string  | `127.0.0.1` | 不是监听地址：Web UI 监听的是 `network_security.bind_interface`（默认 `127.0.0.1`），只要它存在就会忽略本项，而合并过默认值的配置里它总是存在。见下面的“Host 选择规则”。                                                                                                                                                               |
| `port`                 | number  | `8080`      | 范围 `[1, 65535]`                                                                                                                                                                                                                                                                      |
| `debug`                | boolean | `false`     | **目前未生效**：值会被校验，但没有任何地方读取它。Web UI 没有调试模式，与本项的值无关；想要更多日志请调高 `log_level`。通知模块另有自己的 `[notification]` 下的 `debug` |
| `http_request_timeout` | number  | `30`        | HTTP 请求超时（秒），范围 `[1, 600]`                                                                                                                                                                                                                                                   |
| `http_max_retries`     | number  | `3`         | HTTP 最大重试次数，范围 `[0, 20]`                                                                                                                                                                                                                                                      |
| `http_retry_delay`     | number  | `1.0`       | HTTP 重试间隔（秒），范围 `[0, 60]`。**目前未生效**：值会被校验，但没有任何地方读取它。`http_max_retries` 的重试（只在连接 Web UI 被拒绝或超时时才会发生）按固定的间隔等待（0、0.5、1.0、2.0 … 秒），与本项的值无关                                                                                                        |
| `log_level`            | string  | `"WARNING"` | MCP 服务端和 Web UI 进程的日志级别，各自在启动时读取一次，所以修改后需要重启 MCP 服务端。大小写不敏感，有效值：`"DEBUG"` / `"INFO"` / `"WARNING"` / `"ERROR"` / `"CRITICAL"`。可被环境变量 `AI_INTERVENTION_AGENT_LOG_LEVEL` 覆盖（环境变量优先）。VS Code 扩展使用方应改 VS Code 设置里的 `ai-intervention-agent.logLevel`（独立维度）。 |
| `external_base_url`    | string  | `""`        | 通知点击跳转使用的外部 Web UI 基地址，例如 `http://ai.local:8080`。留空时，mDNS 开启则回退到 `http://{mdns.hostname}:{port}`，否则回退到监听地址 `http://{bind_interface}:{port}`（`0.0.0.0` 按 `localhost` 处理）。回环或通配地址不会用作点击链接，所以默认配置（`127.0.0.1`、mDNS 关闭）下 Bark 推送不带链接 |
| `ios_a2hs_hint_dismissed` | boolean | `false`  | iOS「添加到主屏幕」横幅是否已关闭；用户关闭横幅时，经 `POST /api/system/ios-a2hs-dismiss` 写入（快捷指令的网页视图不保存 localStorage）。改回 `false` 可再显示。 |
| `replace_older_web_ui` | boolean | `true`    | 新版 MCP 服务发现端口上有一个旧版 Web UI，它在本机、又没有任何任务（没有在等的、在显示的，也没有刚回答完的）时，会停掉它并起一个自己这个版本的。`false`：永远不停它，MCP 服务继续使用它，并记一次点名这个键的 `WARNING`。只有 MCP 服务读它，下一次反馈请求就生效。见[故障排查 第 1 条](troubleshooting.zh-CN.md#1-web-ui-启动失败端口被占用) |

### `network_security`（网络安全）

控制 Web UI 绑定网卡与访问控制。

| 配置项                   | 类型     | 默认值      | 说明                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| ------------------------ | -------- | ----------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `bind_interface`         | string   | `127.0.0.1` | `127.0.0.1`（默认）：仅本机。`0.0.0.0`：所有接口，手机或别的电脑要访问就要用它（见 [iPhone 推荐用法](#iphone-推荐用法快捷指令--bark)）。不是回环地址的任何地址都会启用[令牌墙](#令牌墙)                                                                                                                                                                                                                                                                                                                                                                                |
| `allowed_networks`       | string[] | （见模板）  | CIDR 白名单                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| `blocked_ips`            | string[] | `[]`        | IP 黑名单                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| `trusted_hosts`          | string[] | `[]`        | 额外允许的 HTTP `Host` 头具体值。程序默认已信任回环地址（`localhost`、`127.0.0.1`、`::1`）、具体的 `bind_interface`、`mdns.hostname`，以及 `web_ui.external_base_url` 的主机名。`bind_interface` 为 `0.0.0.0` 或 `::` 时，还会信任本机网卡在请求到来时的每个 IP 地址，所以 `http://<本机 IP>:<端口>` 能打开，换网络之后也一样。仅当反向代理、自定义 DNS、隧道域名或 VS Code 自定义 `serverUrl` 使用其它主机名时才需要追加。通配符/后缀模式（如 `*.example.com` 或 `.example.com`）会被忽略。不要填写 `0.0.0.0` 或 `::`；它们是监听地址，不是请求 Host。                                                                                                              |
| `trusted_proxy_hops`     | integer  | `1`         | 访客和 Web UI 之间有几层反向代理（`0`–`8`）。只有来自 Web UI 所在机器的连接（同机反向代理）才会读取 `X-Forwarded-For`；客户端是从右数这么多项的那个地址，因为每一层代理把它看到的地址追加在右边，更左边的都是访客自己写的。`1`：一层代理（如 nginx）；`2`：CDN → nginx → Web UI；`0`：不信任这个头（经本机代理来的请求都按 `127.0.0.1` 算）。访问控制、限流和令牌墙用的是同一个地址。不是 0 到 8 的整数一律按 `1` 处理并打 warning。详见[部署](deployment.zh-CN.md#反向代理后面的客户端地址)。                                |
| `access_control_enabled` | boolean  | `true`      | 是否启用访问控制                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| `api_token`              | string   | `""`        | 可选 token，有两个用处。一是[令牌墙](#令牌墙)：`bind_interface` 不是回环地址时，不在本机的客户端要出示它，否则 Web UI 回 `401`。二是 `POST /api/system/log-level` 这类敏感写入接口：不在回环地址的调用者用 `Authorization: Bearer <token>` 或 `X-API-Token: <token>`；回环地址的调用者始终放行（令牌墙还放行这台电脑自己网卡的地址，这些接口不放行）。留空（默认）：`bind_interface` 是回环地址时没有变化；是别的地址时，令牌墙拒绝除本机外的所有客户端。至少 16 个字符，至多 256 个字符（更短的会被丢弃，更长的只保留前 256 个字符，都记 `WARNING`）。token 里的空白和控制字符会被去掉，同样记 `WARNING`。生成：`openssl rand -hex 32`，或 `POST /api/system/rotate-api-token`（见[令牌墙](#令牌墙)）。见[部署](deployment.zh-CN.md#反向代理后面的客户端地址)。 |
| `api_token_rotated_at`   | string   | `""`        | 上次 `POST /api/system/rotate-api-token` 的 ISO-8601 UTC 时间，自动写入；`GET /api/system/api-token-info` 用于 token 龄期。空=未轮换。勿手改。非法值清空并 warning。                                                                                                                                                                                                                                                                                                                                                  |

类型错误通常只影响单项：该项回退并 `WARNING`，同段其他项仍生效（`blocked_ips` 是例外，见下）。
`network_security` 写成不是表的东西（字符串、数字、数组、表的数组）也一样处理：运行中保留上一份规则；新启动时，只允许来自回环地址的请求。
`blocked_ips` 不是列表、或有不是 IP 地址也不是网段的条目时同样处理。修好文件后约 2 秒内恢复。

**Host 选择规则**：

- MCP 服务端启动 Web UI 时的监听地址：设置了环境变量 `AI_INTERVENTION_AGENT_WEB_UI_HOST` 就用它，否则用 `network_security.bind_interface`（默认 `127.0.0.1`：只有本机能访问；手机或别的电脑要访问，改成 `0.0.0.0` 或某个局域网地址）。服务端从不为此读取 `web_ui.host`，所以只改它 **不会**改变监听地址（`web_ui.host = "0.0.0.0"` 不会让 Web UI 对网络开放，要用 `network_security.bind_interface = "0.0.0.0"`）。早先版本生成的 `config.toml` 里写着 `bind_interface = "0.0.0.0"`，不改这一行就仍然监听所有网卡。
- HTTP `Host` 校验与 IP 白名单是两层不同边界：`trusted_hosts` 描述浏览器/代理可以使用哪些主机名，`allowed_networks` 描述哪些客户端来源网段可以访问。
- 默认允许 `localhost`、`127.0.0.1`、`[::1]`、`mdns.hostname`（默认 `ai.local`）、配置的具体 bind host/IP，以及 `web_ui.external_base_url` 中的主机名。监听 `0.0.0.0` 或 `::` 时，也允许本机网卡的 IP 地址。程序在每个请求到来时现查这些地址，所以换 Wi‑Fi 不用重启。不在名单里的域名会被拒绝，这是对 DNS 重绑定的防护。不在本机的客户端即使用 IP 地址访问，也仍要出示[令牌](#令牌墙)；本机的浏览器不用。
- 浏览器写操作另做同源校验（`403 cross_origin_write_blocked`）。无 `Origin` 的
  客户端放行。nginx 改写 `Host` 时设置 `web_ui.external_base_url` 或
  `trusted_hosts`（见 [故障排查 §19](troubleshooting.zh-CN.md#19-web-ui-里的按钮没反应浏览器里看到-403-cross_origin_write_blocked)）。

#### 令牌墙

Web UI 监听的地址不只是本机时，令牌墙会要求客户端出示 `network_security.api_token`。

- **何时启用**：监听地址不是回环地址。MCP 服务端启动的 Web UI，看 `bind_interface` 或 `AI_INTERVENTION_AGENT_WEB_UI_HOST`；你手动启动的 `ai-intervention-agent web`，看 `--host`。`0.0.0.0`、`::`、局域网地址和 `localhost` 以外的任何主机名都会启用。监听回环地址时没有令牌墙，同机反向代理后面也一样。
- **问谁要**：每个不在本机的客户端。本机的客户端不用 token 就能通过：MCP 服务、访问 `http://localhost:8080` 的浏览器和 VS Code 面板。监听所有地址（`0.0.0.0`、`::`）的 Web UI，还把这台电脑网卡的地址也算作本机：本机的浏览器打开 `http://ai.local:8080` 或 `http://<局域网IP>:8080` 不用 token。操作系统把网卡地址报告为这类请求的来源地址，别的电脑发不出这个来源地址。Web UI 在每个请求到来时现查网卡，所以换 Wi‑Fi 不用重启。只监听一个地址的 Web UI 不算网卡（本机的程序和本机的代理在那里看起来一样）：只有回环地址算本机。同机代理后面，客户端是 `trusted_proxy_hops` 选出的那个访问者。请求从网卡地址来，又带着 `X-Forwarded-For`、`Forwarded` 或 `X-Real-IP`，就是代理的访问者，要出示 token；同机的代理请连 `127.0.0.1`。请求从 `127.0.0.1` 来，带着 `X-Forwarded-Proto`、`Forwarded` 或 `X-Real-IP`，却没有可用的 `X-Forwarded-For`，说明代理没有说访问者是谁。`trusted_proxy_hops` 是 1 或更大时，这个访问者同样要出示 token，日志里记一次 `WARNING`；请让代理发送 `X-Forwarded-For`。启动程序或改运行中服务设置的路由有自己的规则，网卡地址也一样：`POST /api/system/log-level`、`POST /api/system/open-config-file` 和 `GET /api/system/open-config-file/info` 要回环地址或 token，`POST /api/system/rotate-api-token` 和 `GET /api/system/api-token-info` 只认回环地址。在 `http://ai.local:8080` 的浏览器里，打开配置文件的按钮保持关闭；要用它，请打开 `http://localhost:8080`。
- **哪些保持开放**：页面文件（`/static/css/`、`/static/js/`、`/static/locales/`、`/static/lottie/`、`/fonts/`、`/icons/`、`/sounds/`）、`/favicon.ico`、`/manifest.webmanifest`、`/offline.html`、`/notification-service-worker.js`、`/api/health`、`/api/system/health` 和 `POST /api/session`。其他路由都在墙后，以后新增的路由也一样。
- **浏览器**：没带 token 的页面请求得到登录页。访问者贴上 token，或打开 `http://ai.local:8080/#token=<token>`（浏览器不会把 `#` 后面的文字发出去）。链接里有 token：页面读过之后会把它从地址栏去掉，但浏览器历史、书签或聊天记录里可能还留着。介意的话，把 token 贴进输入框。随后 `POST /api/session`（正文 `{"token": "<token>"}`）设置 cookie `aiia_session_<端口>`，有效 30 天（HttpOnly、`SameSite=Lax`；服务器告诉 Web UI 是 HTTPS、或本机上的代理发 `X-Forwarded-Proto: https` 时加 `Secure`，见[部署](deployment.zh-CN.md#令牌墙)）。换了 token，所有浏览器都要重新登录：下一个请求被拒绝，已经打开的事件流在下一个事件时结束（没有事件时最多 25 秒）。已经打开的页面在下一次读任务列表时发现（约 30 秒内；后台标签页在重新显示时），自己刷新一次，回到登录页。页面里有刷新会丢掉的文字或图片时，它不刷新：保留它们，提示登录已失效，等你自己刷新。然后再登录一次。
- **脚本和代理**：发 `Authorization: Bearer <token>` 或 `X-API-Token: <token>`。反向代理可以加这个头。
- **错误的 token**：同一个地址在 60 秒内发出 10 次错误的 token，会得到带 `Retry-After` 的 `429`，这时发对的 token 也一样，要等到它最早的一次错误满 60 秒。其他地址和本机的客户端不受影响。共用一个地址的访问者（例如容器网关后面的所有访问者）共用一份计数：其中一个人可以让其他人等待。
- **没有设置 token**：除本机外的所有客户端都得到 `401`，错误码是 `token_not_configured`，启动时日志有一条 `WARNING`。监听 `0.0.0.0` 的 Web UI 在 `127.0.0.1` 上应答：在那里用 `curl -X POST http://127.0.0.1:8080/api/system/rotate-api-token` 生成 token。只监听一个局域网地址的 Web UI 在 `127.0.0.1` 上不应答，本机的 MCP 服务连的就是那个地址，也会被拒绝。请把 `api_token` 写进 `config.toml`，Web UI 约 2 秒内生效。
- **MCP 服务**：设置了 `api_token`，并且 Web UI 的地址不是回环地址时，发 `X-API-Token`。它从不把 token 发给回环地址。Web UI 回 `401` 时，`interactive_feedback` 会在原因里写出 `network_security.api_token`（连续失败第三次起）。写进 `config.toml` 的 token 约 2 秒内到达运行中的 MCP 服务。
- **VS Code**：扩展发不了 token。把 `ai-intervention-agent.serverUrl` 设成本机的地址。别的电脑上的 Web UI 用 SSH 隧道（`ssh -L 8080:127.0.0.1:8080 <host>`）和 `http://localhost:8080`。
- **局限**：令牌墙不加密任何东西。走明文 HTTP 时，网络上的机器读得到 token 和 cookie。令牌墙在 `allowed_networks` 和 `blocked_ips` 之后检查，所以那两项先起作用。

### `mdns`（mDNS / 局域网服务发现）

用于通过 `ai.local` 访问，并让局域网工具发现服务（DNS-SD / `_http._tcp.local`）。

| 配置项         | 类型             | 默认值                  | 说明                                                                                                                 |
| -------------- | ---------------- | ----------------------- | -------------------------------------------------------------------------------------------------------------------- |
| `enabled`      | boolean / string | `"auto"`                | `true` 强制启用（`bind_interface` 是回环地址时仍不发布，只记一条警告）；`false` 强制禁用；`"auto"`（默认）= 自动检测 |
| `hostname`     | string           | `ai.local`              | mDNS 主机名（发布后，局域网里的浏览器可访问 `http://ai.local:8080`）                                                 |
| `service_name` | string           | `AI Intervention Agent` | DNS-SD 服务实例名（用于服务发现列表展示）。按 UTF-8 计最多 63 字节，不能含控制字符；否则不发布 mDNS，只记一条警告    |
| `auto_refresh` | boolean          | `true`                  | 网络变了或电脑睡醒后，自动重新发布 mDNS，`ai.local` 不用重启服务就能继续用。`false` 只在启动时发布一次              |

`enabled` 为 `"auto"` 时，只要 `bind_interface` 不是回环地址（`127.0.0.1`、`localhost`、`::1`），就自动启用 mDNS。
默认值是 `127.0.0.1`，所以改成局域网地址之前什么都不会发布。程序优先选「看起来是物理网卡」的 IPv4 地址，
并避开局域网里别的设备连不到的网卡：容器和虚拟机的网桥（`docker0`、`br-*`、`bridge100`）、
隧道（`*tun*`、`tailscale*`，以及 Surge 这类代理软件的 TUN）、macOS 的系统接口（`awdl0`、`llw0`），
还有代理软件拿来当假 IP 的 `198.18.0.0/15` 地址段。都不剩时什么也不发布（见下）。想固定发布某个 IP，
就把 `network_security.bind_interface` 设成这个 IP，不要设成 `0.0.0.0`。`hostname` 冲突时，启动日志会记一条错误，
但 Web UI 照常启动（用 IP 或 `localhost` 访问）。mDNS 只帮客户端发现服务，不会绕过 `allowed_networks` 和
`access_control_enabled`。

带引号的 `"true"` 或 `"false"` 和布尔值一样，词 `1`、`yes`、`on`、`enabled` 与 `0`、`no`、`off`、`disabled`
也行（不分大小写）；其他字符串按 `"auto"` 处理。MCP 服务生成推送链接时用同一条规则。

`enabled = true` 在回环地址上也不发布：程序记一条警告并跳过。这时 `web_ui.external_base_url` 留空的回退仍然用 mDNS
主机名作通知点击链接，所以要同时把 `bind_interface` 改成局域网地址。

mDNS 会跟着网络走。换了 Wi‑Fi、插拔网线、IP 变了、电脑从睡眠中醒来，程序会在约 10 秒内撤掉旧记录，
按当时的网络重新发布。没发布成的（还没有网络，或 mDNS 端点起不来）会再试：间隔 10、20、40、80、160、320 秒，
之后每 10 分钟一次，直到发布成功，没有次数上限。同一轮的前六次失败会写日志并打印，之后只写进 DEBUG 日志；
没有可用地址（Wi‑Fi 关着、新网络还没给地址、或者只剩 VPN 和虚拟机的网卡）时，程序撤掉旧记录、什么也不发布，等地址出现；它从不发布隧道的地址，因为手机连不到。换了网络或电脑睡醒，间隔从 10 秒重新算。重新发布用的是服务启动时读到的设置，
所以改了 `mdns.*` 仍然要重启。`auto_refresh = false` 关掉这一切：只在启动时发布一次。

### `feedback`（反馈/超时）

控制等待时间、自动回复的文字、回复框里 `/` 选择器扫描的 skill 目录，以及提问里本地图片的读取范围。

| 配置项                  | 类型     | 默认值                                     | 说明                                                                                                                                  |
| ----------------------- | -------- | ------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------- |
| `backend_max_wait`      | number   | `600`                                      | 后端最大等待（秒），范围 `[10, 7200]`；只限制第一次等待，见下面的超时规则                                                             |
| `frontend_countdown`    | number   | `240`                                      | 自动回复倒计时（秒），范围 `[10, 3600]`（小于 10 的正数按 10 处理）；`0`（或任意非正整数）关闭                                        |
| `resubmit_prompt` | string | `"**现在我有事出远门，请你自动的继续任务，等我回来时我要看到你还在工作，我如果回来了我会和你说，不要结束任务，不要长时间等待！！！**\n\n这是你的项目，从积极进取的角度出发，按你推荐来继续任务。\n\n- 如果出现问题，仔细分析和深度思考以及网络搜索，并且考虑边界情况，不希望出现类似的说是解决了、可以了，然后去实际测试，结果还是不行的情况，特别是非但没有解决老问题，还出现了新问题。\n- 代码和测试结果不要有 warning、error 这些信息，如果有，请修复\n- 需要我做决定，或者任务全部完成时，请调用 interactive_feedback 工具向我反馈，不要自己结束"` | 无人回答（倒计时结束、等待超时）或出错时 AI 读到的话。默认值告诉 AI：你不在，要继续干活、不要长时间等待；需要你做决定或任务做完时，再调用 `interactive_feedback` 工具 |
| `resubmit_followups`    | string[] | `[]`                                       | 连续第 2、3…轮没人回答时 AI 读到的句子；第 1 轮是 `resubmit_prompt`（见下文）。`[]` = 每一轮都是 `resubmit_prompt`                    |
| `resubmit_mode`         | string   | `"escalate"`                               | `"escalate"` = 依次用完后一直用最后一句；`"rotate"` = `resubmit_prompt` 和后续句子轮流                                                |
| `prompt_suffix` | string | `"\n\n- **禁止使用子代理！**\n- **禁止等待终端、等待任何超过 60s，你有这个能力来在原本应该等待的时候正常工作。**\n- **只能通过 interactive_feedback 工具对我进行询问，禁止直接询问或结束任务询问**\n- **如果调用工具发生错误，需要坚持再次使用 interactive_feedback 工具询问，而不是自作主张，直到工具调用成功**\n\ninteractive_feedback 工具使用细节：\n- 需求不明确时使用 interactive_feedback 询问澄清，提供预定义选项，提问时给出你的推荐/默认答案\n- 在有多个方案的时候，需要使用 interactive_feedback 询问，提问时给出你的推荐/默认答案，而不是自作主张\n- 在有方案/策略需要更新时，需要使用 interactive_feedback 询问，提问时给出你的推荐/默认答案，而不是自作主张\n- 即将完成请求前必须调用 interactive_feedback 请求反馈\n- 在没有明确通过使用 interactive_feedback 询问并得到可以完成任务/结束时，禁止主动结束对话/请求"` | 加在每条回复末尾的附加语。默认值以一个空行开头（TOML 转义写作 `\n\n`），并规定 AI 怎样使用 `interactive_feedback` 工具：只通过它提问、给出推荐答案、结束前先请求反馈、不擅自结束对话。原样复制到 `config.toml` 即可（加载时 TOML 解析器会把 `\n` 还原成真实换行）。空字符串 = 不加附加语 |
| `prompt_suffix_presets` | table[]  | `[]`                                       | 任务的 `loop_phase` / `header_label` 符合条件时换一个附加语（表的列表，见下文）                                                       |
| `skill_dirs`            | string[] | `["auto"]`                                 | 回复框 `/` 选择器扫描的目录（见下文）；`"auto"` = 常见位置，`[]` 关闭选择器                                                           |
| `local_image_dirs`      | string[] | `["auto"]`                                 | 提示词里的本地图片可以从哪些目录读取（见下文）；`"auto"` = MCP 客户端声明的工作区目录 + 系统临时目录，`[]` 关闭该功能                 |

**超时规则**：

当 `frontend_countdown <= 0`：

`后端等待 = max(backend_max_wait, 260)`

否则：

`后端等待 = min(max(前端倒计时 + 40, 260), backend_max_wait)`

倒计时关闭时，小于 260 的 `backend_max_wait` 按 260 处理（该键仍接受 `[10, 7200]`）。倒计时开启时，`backend_max_wait` 只限制第一次等待，之后下面的探测会让后端一直等到倒计时结束。260 秒的下限是有意的：过小的超时会在用户来得及回答之前就结束任务（见 [troubleshooting.zh-CN.md](troubleshooting.zh-CN.md)）。

`后端等待` 只是第一次等待。等待结束时，服务端会问一次任务还剩多少前端倒计时；还有剩余就再等「剩余时间 + 40 秒」，之后再问一次，最多问 50 次。
`backend_max_wait` 仅在倒计时关闭或已耗尽时才是硬上限。你在输入框里打字时（最近 10 秒内有按键），网页和 VS Code 面板会在剩余不超过 15 秒时把倒计时延长 60 秒，走到 0 时也停住而不提交；每个提问最多 30 次，另有 3 次手动延长。`POST /api/tasks/<id>/freeze` 冻结的任务仍在 `后端等待` 结束。

等待期间每 20 秒发进度；Cursor IDE 可借此续期。CLI `agent acp` 约 60 秒超时，见 [故障排查](troubleshooting.zh-CN.md#20-调用在大约两分钟后以-mcp-error--32001-request-timed-out-结束)。

**提示语切换**（`resubmit_followups`、`resubmit_mode`、`prompt_suffix_presets`）：

连续无人回答时按 `resubmit_prompt` → `resubmit_followups` 推进（`escalate` 重复最后
一句；`rotate` 循环）。有人回答就清零，计数按 MCP 进程分别算。`prompt_suffix_presets`
按 `loop_phase` / `header_label` 匹配（不分大小写，分别最多比较 32 / 16 个字符），某一行
匹配时覆盖 `prompt_suffix`。最多 20 条、每条 100000 字符。

- **在页面里编辑。** Web UI「回复」里有名为“第 2 次起换一种说法”的折叠区和名为“特定提问换一种附加语”的折叠区。VS Code 扩展的设置面板在“回复”分组里有同样的两个折叠区。`POST /api/update-feedback-config` 读不出的值返回 `400 invalid_value`。内联表与 `[[feedback.prompt_suffix_presets]]` 二选一（先删 `prompt_suffix_presets = []`）。

```toml
[feedback]
# 自己写的一句短话。默认值是上表里的那一长段。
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

**`/` 选择器**（`skill_dirs`）：在回复框里于词首键入 `/`，会列出运行 Web UI 的机器上的 skill 与命令。`"auto"` 扫描项目
和用户主目录下常见的 `.cursor`、`.agents`、`.claude`、`.codex` 目录。其他路径按目录处理；名为 `commands` 或
`prompts` 的文件夹里的 `*.md` 会作为命令列出。缓存 30 秒，最多 1000 条。`[]` 关闭选择器（热加载）。

**本地图片**（`local_image_dirs`）：`interactive_feedback` 里的 Markdown 或 `<img>` 本地路径由 MCP 服务端读取，并在 Web UI 里显示。
`<img src="…">` 标签会被一张 Markdown 图片取代，只保留标签的 `alt` 文本。`"auto"` 用 MCP 工作区根目录加系统临时目录。
只读取 png/jpeg/gif/webp/bmp/avif 文件；每条提示词最多 8 张，单张不超过 8 MB，合计不超过 16 MB。图片只存在内存里。`[]` 关闭这个功能（下次工具调用时生效）。

## 最小示例

```toml
[web_ui]
port = 8080

[feedback]
frontend_countdown = 240
```

## iPhone 推荐用法：快捷指令 + Bark

手机要先能访问到这台电脑。Web UI 默认只监听 `127.0.0.1`，只有本机打得开：在 `config.toml` 里把 `network_security.bind_interface` 设成 `"0.0.0.0"`（或这台电脑的局域网地址），再重启 MCP 服务。默认的 `allowed_networks` 已经放行内网网段；设置之前请先看[示例：SSH 远程绑定](#示例ssh-远程绑定到非默认端口)下面的安全提示。

手机不在本机，所以[令牌墙](#令牌墙)会向它要 `network_security.api_token`。先生成一个（在本机运行 `curl -X POST http://127.0.0.1:8080/api/system/rotate-api-token`，或者把 `api_token` 写进 `config.toml`）。浏览器打开页面后登录一次就会保存 cookie。快捷指令的网页视图可能不保存它，所以把 token 放进快捷指令的地址（下面第 3 步）：`http://ai.local:8080/#token=<你的 api_token>` 每次启动都会自动登录。

手机上最顺手的打开方式是把 Web UI 包进一个快捷指令（Shortcuts），
再让 [Bark](https://github.com/Finb/Bark) 通知点击后直接启动它：
免地址栏、免安装、原生 App 般的体验：

1. 打开 iPhone 自带的「快捷指令」（Shortcuts）App。
2. 点击右上角 **+** 新建一个快捷指令，顶部命名为 `ai intervention agent`。
3. 添加第一个动作：搜索 **URL**，填入你的 Web UI 地址（例如 `http://ai.local:8080/#token=<你的 api_token>`）。
4. 添加第二个动作：搜索 **显示网页**（旧版本叫「显示网页视图」），它会自动连接上一步的 URL。

然后在 `config.toml` 的 `[notification]` 段启用 Bark，并让点击推送后的动作指向这个快捷指令：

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
