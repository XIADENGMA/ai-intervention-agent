# notification_manager

> 英文 signature-only 版本（仅函数 / 类签名速查）：[`docs/api/notification_manager.md`](../api/notification_manager.md)

统一管理 Web、声音、Bark、系统等多渠道通知（单例，线程安全）。

## 函数

### `_new_provider_stats() -> dict[str, Any]`

Return the default per-provider stats payload.

### `_get_or_create_provider_stats(stats_root: dict[str, Any], provider_name: str) -> dict[str, Any]`

Return provider stats, allocating default dicts only when missing.

### `_get_inflight_file_dir() -> Path | None`

解析 in-flight 持久化文件所在目录。

优先用 ``get_config().config_file`` 的 ``parent``，与配置文件同目录（Linux 多为
``~/.config/ai-intervention-agent/``，macOS 多为
``~/Library/Application Support/ai-intervention-agent/``）。

config 模块不可用（例如单测隔离）时返回 ``None``，调用方应跳过持久化，勿写入 cwd。
读 ``config_file`` 失败时记 DEBUG 并返回 ``None``。

### `_interpreter_is_exiting() -> bool`

解释器是否已在退出流程中（``threading._shutdown`` 已启动）。

退出时先跑 ``threading._shutdown``，再跑 ``atexit``；线程池 worker 会把
``ThreadPoolExecutor`` 标为已关闭，而此时 ``NotificationManager.shutdown()``
可能尚未执行，``_shutdown_called`` 仍为 ``False``。主线程在 ``_shutdown`` 里
会被标为已结束，``threading.main_thread().is_alive()`` 为 ``False`` 可据此判断。

### `_deciding_types(types: list[NotificationType]) -> list[NotificationType]`

决定事件是否送达、哪些渠道要重试的渠道：Bark 和系统通知；一个都没要求时才看其余渠道。

### `_shutdown_global_notification_manager()`

## 类

### `class NotificationConfig`

通知全局与各渠道（Web、声音、Bark、系统等）的配置模型。

#### 方法

##### `clamp_sound_volume(cls, v: float) -> float`

##### `coerce_retry_count(cls, v: Any) -> int`

##### `coerce_retry_delay(cls, v: Any) -> int`

##### `coerce_bark_timeout(cls, v: Any) -> int`

##### `strip_bark_text(cls, v: Any) -> Any`

去掉首尾空白；从聊天或笔记复制的地址和密钥常带空格或换行。

##### `normalize_bark_option(cls, v: Any, info: ValidationInfo) -> Any`

每个 Bark 可选参数按 ``bark_options`` 里它自己的规范化函数处理（从不抛异常，写坏的值回到默认）。

##### `validate_bark_action(cls, v: str) -> str`

##### `warn_bark_config(self) -> 'NotificationConfig'`

##### `from_config_file(cls) -> 'NotificationConfig'`

从配置文件 notification 段加载配置，sound_volume 自动转换 0-100 到 0.0-1.0

注意：get_section() 已通过 Pydantic 段模型（NotificationSectionConfig）完成
类型强转（SafeBool/ClampedInt）和范围钳位，此处不再做类型转换或范围检查；
只有 ``sound_volume`` 要从 0-100 换算成 0.0-1.0。

### `class NotificationManager`

通知管理器单例：提供者注册、事件队列、配置与回调；线程安全。

#### 方法

##### `__init__(self)`

初始化配置、提供者字典、事件队列、线程池和回调

##### `reset_for_testing(self) -> None`

Test-only：重置 ``notification_manager`` 单例状态。

清空全局单例上的队列、统计、回调、延迟定时器与 inflight 记录，使
``from ai_intervention_agent.notification_manager import notification_manager``
的调用方（例如 Web 路由）每条用例前看到一致的空状态。

要独立对象用 ``_create_test_instance()``；要沿用同一单例引用但归零状态用本方法。
``tests/conftest.py`` 的 ``_isolate_config_and_notification_singletons`` 会在每条
用例开始前自动调用 ``reset_for_testing()``；用例结束时它另外调用 ``shutdown`` 和
``restart``，不调用本方法。

会重置：``_stats``（含 providers 子表）、``_callbacks``、``_delayed_timers``、
``_provider_latency_histograms``、``_finalized_event_ids``、``_event_queue``、
``_inflight_persisted_ids``、``_inflight_seen_at_startup``；pending 定时器会 cancel。

不重置（保留 singleton integrity / lifecycle）：``config``（仍由 ConfigManager 控制）、
``_initialized``（避免再次触发 ``__init__`` 读配置文件）、``_executor``（由 shutdown 与
restart 管理 lifecycle）、``_worker_thread`` 和 ``_stop_event``（没有代码使用它们，
只在 ``__init__`` 里赋初值），以及 ``_stats_lock`` 等 lock 对象本身（只覆盖锁内 state，
不替换 lock 实例）。

请勿把本方法改成「全部清空」：替换并发中仍被持有的 lock 或 executor 会引入新的 flake。

##### `register_provider(self, notification_type: NotificationType, provider: Any) -> None`

注册通知提供者（需实现 send(event) -> bool）

##### `get_provider_latency_histograms_snapshot(self) -> dict[str, dict[str, Any]]`

返回 provider latency histogram 快照（深 copy）。

形态与 ``mcp_tool_call_metrics.get_mcp_tool_call_latency_snapshot``
对齐：``buckets`` 字典自动附加 ``+Inf`` 键，值 == count。
若某 provider 还从未发送过，不出现在返回字典里。

返回值是新建 dict，调用者修改不会污染内部状态。

##### `add_callback(self, event_name: str, callback: Callable) -> None`

添加事件回调（如 notification_sent, notification_fallback）

##### `trigger_callbacks(self, event_name: str) -> None`

触发指定事件的所有回调，异常不中断后续回调

##### `send_notification(self, title: str, message: str, trigger: NotificationTrigger = NotificationTrigger.IMMEDIATE, types: list[NotificationType] | None = None, metadata: dict[str, Any] | None = None, priority: NotificationPriority | str = NotificationPriority.NORMAL, skip_unavailable: bool = False) -> str`

发送通知主入口，返回事件ID。types=None 时根据配置自动选择渠道。

skip_unavailable=True 时，没有已注册提供者的渠道（配置里关闭或当前环境不支持）
被直接丢弃，而不是算作发送失败并重试。
系统通知的提供者只要环境支持就会注册，所以 system_enabled 在这里单独检查。

一个渠道都不剩就不创建事件，返回 ""：``types`` 是空列表，或自动选择时配置里的渠道
全关着（声音只开了静音也算）。事件一旦创建，就计入 ``events_total`` 并写进 in-flight
文件，而没有渠道的事件永远走不到 ``_mark_event_finalized``；它会一直算"在飞行中"，
重启后还会被当成"上次没投递出去"。

##### `retract_task(self, task_id: str, timeout: float | None = None) -> None`

任务结束（已答、超时、取消、退出）时撤回该任务的 Bark 推送。

``timeout`` 为 ``None``（平时）时交给 Bark 渠道自己的守护线程，立刻返回，调用方（MCP 的
事件循环）不会被 Bark 服务器拖住，进程退出也不会等它；给了秒数时在当前线程里做，每个请求
最多等这么久，用于进程退出（线程池那时已经不收新任务了）。Bark 渠道没开、这个任务没有
推送要撤时什么也不做。从不抛异常。

##### `wait_for_retractions(self, timeout: float) -> bool`

等 Bark 渠道后台撤回做完，最多 ``timeout`` 秒；返回是否已全部结束。

进程退出时用：撤回线程是守护线程，不等就可能还没把删除发出去进程就没了。没有 Bark 渠道
就没有什么可等，返回 ``True``。从不抛异常。

##### `shutdown(self, wait: bool = False, grace_period: float = 0.0) -> None`

关闭管理器，取消延迟 Timer 并关闭线程池（幂等）。

参数：
    wait: ``True`` 时阻塞直到全部 worker 完成（与
        ``ThreadPoolExecutor.shutdown(wait=True)`` 同语义）；
        ``False`` 时仅取消 pending future、不等 in-flight。
    grace_period: ``wait=False`` 时的额外宽限窗口（秒）。
        取值 ``> 0`` 表示：在 ``shutdown`` 调用线程上 best-effort
        ``join`` 每个 worker 线程，最多累计 ``grace_period`` 秒，
        让正在跑的 Bark 请求和系统通知有机会自然收尾，避免
        ``atexit`` 阶段 in-flight 被切断后才意识到（log 已经
        关、进程已经在 cleanup）。超出 ``grace_period`` 即返回，worker 仍由
        主进程退出阶段 join（worker 默认 non-daemon）。

    未把 worker 标为 daemon：子类化 ``ThreadPoolExecutor`` 改私有
    ``_adjust_thread_count`` 跨 Python 版本不稳。``grace_period`` 只遍历
    ``_threads`` 做限时 join，不改线程池行为。典型宽限 1–3 秒，在送达通知与
    尽快退出之间折中。

##### `restart(self) -> None`

shutdown 后重建线程池

##### `get_config(self) -> NotificationConfig`

返回当前配置对象引用

##### `refresh_config_from_file(self, force: bool = False) -> None`

从配置文件刷新配置（force=True 强制刷新）。

文件 mtime 与 ``ConfigManager.cache_epoch`` 均与上次应用时相同才跳过。
只看 mtime 不够：``ConfigManager`` 的监听线程最多 2 秒后才把磁盘上的新内容读进内存，
这段时间里来的刷新读到的是旧内容，却把新 mtime 记了下来；监听线程随后载入新内容，
下一次刷新比较 mtime 发现相同，直接返回，改动永远没有生效（MCP 服务每来一个新任务
就刷新一次，窗口并不罕见）。epoch 在读配置段之前取：读到旧内容的刷新记下的
也是旧 epoch，载入之后会再跑一次。

##### `update_config(self) -> None`

更新配置并持久化到文件

##### `update_config_without_save(self) -> None`

仅内存更新配置，不写文件。bark_enabled 变化时自动更新提供者。

要么全部生效，要么都不生效：配置模型对每次赋值做校验
（``validate_assignment=True``），不能转成布尔的值（``None``、列表、``"maybe"``）
会在循环中途抛 ``ValidationError``；此前它前面的字段已经生效、后面的没有，
调用方拿到失败却留下半个更新。现在抛出之前先把已赋值的字段放回原值，
Bark 提供者也只在整批更新成功后才调整。

##### `get_status(self) -> dict[str, Any]`

返回管理器状态：enabled/providers/queue_size/config/stats。

另含 ``inflight_persisted_count``（当前持久化中的 in-flight 数量）与
``inflight_seen_at_startup``（启动时读到的上次未完结事件元数据；不自动重发）。
