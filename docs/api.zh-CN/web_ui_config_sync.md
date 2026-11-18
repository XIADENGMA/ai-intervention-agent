# web_ui_config_sync

> 英文 signature-only 版本（仅函数 / 类签名速查）：[`docs/api/web_ui_config_sync.md`](../api/web_ui_config_sync.md)

配置热更新回调，从 web_ui.py 提取的纯逻辑。

## 函数

### `_get_default_auto_resubmit_timeout_from_config() -> int`

从 feedback 段读取默认倒计时：先看 ``frontend_countdown``，没有再看旧键 ``auto_resubmit_timeout``。

两个键都没有、或值读不出来时用内置默认值。

### `_sync_existing_tasks_timeout_from_config() -> None`

配置变更回调：把新的默认倒计时同步到未完成的任务（自己指定过倒计时的任务不动）

### `_sync_network_security_from_config() -> None`

配置变更回调：同步运行中 Web UI 的 network_security 配置。

### `_ensure_network_security_hot_reload_callback_registered() -> None`

确保仅注册一次 network_security 配置热更新回调。

### `_ensure_feedback_timeout_hot_reload_callback_registered() -> None`

确保仅注册一次 feedback.frontend_countdown 热更新回调。

注册时只记录基线（``_LAST_APPLIED_AUTO_RESUBMIT_TIMEOUT``），
不立刻改已有任务；同步只在配置变更回调里执行。

### `_emit_config_changed_to_sse_bus() -> None`

配置变更回调：通过 SSE 总线推一个 ``config_changed`` 事件（带 debounce）。

### `_ensure_config_changed_sse_callback_registered() -> None`

确保仅注册一次 config_changed SSE 推送回调。
