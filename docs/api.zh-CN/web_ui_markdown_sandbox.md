# web_ui_markdown_sandbox

> 英文 signature-only 版本（仅函数 / 类签名速查）：[`docs/api/web_ui_markdown_sandbox.md`](../api/web_ui_markdown_sandbox.md)

在一次性子进程里渲染 Markdown：限时、限内存，到时间就杀掉。

``markdown`` 库对几类文本是平方甚至立方时间。5,000 个连续反引号 20 s 渲染不完，
2 万个 ``[`` 也一样；一长串 ``- `` 会先占约 1.8 GB 内存，才抛出 ``RecursionError``。
进程内的渲染停不下来，还会占住 ``web_ui`` 的渲染锁，别的消息全部排队。

``needs_sandbox`` 挑出可能慢的文本：2,000 字符及以上，或含连续 64 个相同字符。
其余文本在进程内渲染。``render_in_sandbox`` 把挑出的文本交给子进程，超过期限就杀掉
子进程，调用方改用纯文本显示。

子进程只 import ``markdown`` 和扩展，不 import Flask，启动约 0.1 s。

## 函数

### `needs_sandbox(text: str) -> bool`

这条文本要不要进子进程渲染。长度判断在前，所以长文本不会再跑一遍正则。

### `render_in_sandbox(text: str, extensions: list[str], extension_configs: dict[str, dict[str, Any]], timeout_s: float | None = None) -> SandboxResult`

在子进程里把 ``text`` 渲染成 HTML。

返回的 ``reason`` 有四种：``ok``（``html`` 有值）、``timeout``（到期被杀）、
``failed``（子进程异常退出或输出不对）、``unavailable``（子进程起不来）。
``unavailable`` 说不定下一次就好了，调用方别缓存它。

### `serve(stdin: BinaryIO, stdout: TextIO) -> int`

子进程的主体：从 ``stdin`` 读一个 JSON 请求，把 ``{"html": ...}`` 写到 ``stdout``。

任何异常（包括 ``RecursionError`` 和内存不足）都变成退出码 2，
``stderr`` 里只写异常类名。

### `_limit_resources() -> None`

给子进程设 CPU、内存上限，关掉核心转储，并降低优先级。某一项设不上就跳过那一项。

### `main() -> int`

``python -m ai_intervention_agent.web_ui_markdown_sandbox`` 的入口。

## 类

### `class SandboxResult`

一次子进程渲染的结果。

``html`` 只在 ``reason == "ok"`` 时有值。``failed`` 的 ``detail`` 是子进程里抛出的
异常类名（不含异常文字，免得消息内容进日志）。
