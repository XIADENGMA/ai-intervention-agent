# 噪音等级约定

> [English](./noise-levels.md) | 简体中文

四条输出通道（aria-live / toast / 日志 / 状态栏）的广播级别约定。
`tests/test_noise_levels.py` 断言本文登记的锚点在源码中仍存在。

> **现状。** 本页是新代码的约定，不描述当前代码。VS Code 面板（`webview-ui.js`）里没有统一的
> `notify(level, payload)`，没有频率上限，也没有升级熔断。现在面板的所有 toast 都是
> `role="status"` 加 `aria-live="polite"`，默认显示 1.8 秒（`logError` 的错误 toast 为 2.6 秒），
> 状态栏没有颜色状态。Web UI（`app.js`）有自己的 toast 代码：默认 1.8 秒，错误 6 秒。
> 测试只检查 §五 的锚点。

## 一、三级 × 四通道矩阵

| 级别 | aria-live | toast | 日志等级 | 状态栏 |
|------|-----------|-------|---------|--------|
| **critical** | `assertive`（打断朗读） | error toast（约 4s 常驻） | `error` | 红色闪烁 + 强 tooltip |
| **important** | `polite`（当前句后再播） | info / warn toast（约 1.8s） | `info` | 黄色 + tooltip（节流 1s） |
| **quiet** | `off` / 静默 | — | `debug` | tooltip 刷新（节流 5s） |

同一级别同时驱动四个通道。`critical` 必须同时走 assertive、error toast、error 日志与红色状态栏。

## 二、级别语义

### `critical`

用户必须立刻知道，否则任务失败。例：不可重试的 4xx/5xx 提交；SSE 超过 §三 熔断且
服务端不可达；未保存内容可能被覆盖；配置加载失败导致功能禁用。

- 频率：每 3 秒最多 1 次 critical（超出降为 important）。
- 必须可操作（如「重新连接」）。
- 文案用祈使语气（「请重试」，而非「失败了」）。

### `important`

应当知道但不打断。例：连接恢复；保存成功；首次走缓存；后台任务完成且结果已可见。

- 频率：每 1 秒最多 1 次 important。
- 同一 level × 同一原文 3 秒内不重复广播（与 toast 共用 `dedupeKey`）。
- 不写「请立即操作」（那是 critical）。

### `quiet`

状态变化的默认档：SSE 心跳、轮询/缓存命中、状态机迁移（`ConnectionStatus` /
`ContentStatus` / `InteractionPhase`）、UI 显隐、tooltip 刷新。

- aria-live 关闭：不用 `role="status"` / `role="alert"`，也不手写 `aria-live`。
- 状态栏 tooltip 节流 5 秒。
- 日志走 `debug`；VS Code 的 `logLevel` 设置决定能否看到。Web UI 用 `console.debug`；
  `multi_task.js` 调试辅助在设置 `window.AIIA_DEBUG` 前保持静默。

## 三、默认规则与升级熔断

### 默认规则

所有状态变化从 quiet 开始，只有显式 `notify(level, payload)` 才升级。

不要每个 fetch 失败都 `logError(...)`（默认 debug 日志）。不要每个连接变化都
`showToast`（颜色与图标承载 quiet）。屏幕阅读器默认听不到变化，除非 important 或
critical。

### 升级熔断

| 事件家族 | quiet → important | important → critical |
|----------|-------------------|----------------------|
| SSE 连接失败 | 连续 3 次失败 | important 持续 30s 未恢复 |
| 提交失败 | 单次 | 单次不可重试 4xx/5xx |
| 配置加载失败 | N/A | 单次 → critical |
| 保存冲突 | 单次 | 本次提交会丢数据 |

按家族计数；`ConnectionStatus` 回到 `connected` 时清零该家族计数。

### aria-live 去重

同一 level、同一原文，3 秒内不重复广播。与 `showToast` 共用 `dedupeKey`。

## 四、通道语义

### aria-live（浏览器 / webview）

优先 `role="status"`（polite，important）与 `role="alert"`（assertive，critical）。
除 quiet 显式 `off` 外，不要手写 `aria-live`。容器使用 `aria-atomic="true"`。

### toast

视觉用户主通道。`TOAST_DEDUPE_WINDOW_MS`、`TOAST_MAX_VISIBLE` 在 `webview-ui.js`（只属于 VS Code 面板；Web UI 里没有这两个常量）。
统一 `notify` 后 toast 与 aria-live 共用 `dedupeKey`。

### 日志（OutputChannel / console）

只映射噪音级别：critical → `error`；important → `info`；quiet → `debug`。

### 状态栏（VS Code）

`statusBar.text` 立即更新。`statusBar.tooltip`：quiet 节流 5s，important 1s，
critical 立即。`statusBar.backgroundColor` 仅用于 critical（如
`ThemeColor('statusBarItem.errorBackground')`）。

## 五、测试锚点快照

`tests/test_noise_levels.py` 检索：

| ID | 路径 | 内容 |
|----|------|------|
| A1 | `packages/vscode/webview.ts` | `#toastHost` 带 `aria-live="polite"` 与 `aria-atomic="true"` |
| A2 | `packages/vscode/webview-ui.js`（`showToast`） | toast 上 `role="status"` 与 `aria-live="polite"` |
| A3 | `src/ai_intervention_agent/templates/web_ui.html` | `#no-content-status-message` 带 `aria-live="polite"` |
| A4 | `src/ai_intervention_agent/templates/web_ui.html` | `#status-message` 带 `aria-live="polite"` |
| D1 | `packages/vscode/webview-ui.js` | `TOAST_DEDUPE_WINDOW_MS`（当前 `700`） |
| D2 | `packages/vscode/webview-ui.js` | `TOAST_MAX_VISIBLE`（当前 `5`） |

改代码与改本节须在同一提交。测试锁名称；常量数值可在保留声明的前提下微调。

## 六、反例

**`logError` 三通道齐发。** 多数场景只是 important。应走 `notify('important', ...)` 或
按级别的 `notify`。

**SSE 每次 tick 改 tooltip。** quiet 下 `applyStatusBarPresentation` 须对 tooltip 做 5s
节流，不改 `statusBar.text` 的即时性。

**error toast 仍用 polite。** `kind='error'` 应用 `role='alert'`，其余用 `role='status'`。

## 七、review checklist

- [ ] PR 中写明 quiet / important / critical。
- [ ] 四通道与矩阵一致。
- [ ] 使用 `role="status"` / `role="alert"`，不手写 `aria-live`（quiet 除外）。
- [ ] 事件家族有熔断规则。
- [ ] 状态栏 tooltip 按级别节流。
- [ ] 新的用户可见文案遵循 [key 命名约定](i18n.md#key-naming-convention)。
- [ ] 新锚点同时更新本文与 `test_noise_levels.py`。

## 八、自动守护

`tests/test_noise_levels.py`：T1–T5 锚点 grep；T6 检查本文仍含
`critical`、`important`、`quiet` 与通道关键词（含「状态栏」）。
`tests/test_feat_noise_levels_bilingual_parity_r408.py` 让中英两页保持相同结构。
