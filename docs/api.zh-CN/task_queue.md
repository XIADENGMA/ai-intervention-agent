# task_queue

> 英文 signature-only 版本（仅函数 / 类签名速查）：[`docs/api/task_queue.md`](../api/task_queue.md)

线程安全的任务队列：状态、持久化、延迟删除与后台清理。

后台线程每 5秒 扫描一次；已完成任务保留 10秒 后删除，避免 MCP 取结果时 404。

## 函数

### `_prompt_utf8_size_for_guard(prompt: str) -> int`

Return the UTF-8 byte length of ``prompt`` for the size gate.

A prompt of at most ``_PROMPT_WARN_BYTES / 4`` characters cannot go over either limit
(a character takes at most 4 bytes), so the function skips the encoding and returns
the character count.

### `_normalize_optional_text(value: Any, max_length: int) -> str | None`

Strip 可选自由文本字段；空串返回 ``None``，超长截断到 ``max_length``。

### `_as_utc(moment: datetime) -> datetime`

Naive datetimes are read as UTC so aware and naive values can be compared.

### `_parse_utc_timestamp(value: Any) -> datetime | None`

ISO-8601 text (as the ledger stores it) -> aware datetime; ``None`` if unreadable.

### `_capture_all_thread_stacks() -> str`

采集进程内所有线程的当前调用栈，拼成可读字符串。

### `_scan_pending_and_dump_slow() -> int`

单次扫描：把超时但尚未 dump 的 record 拣出来，dump 全栈到 logger.error。

### `_lock_watchdog_loop() -> None`

daemon 后台线程主循环：用 Event 而非裸 ``time.sleep``，方便测试唤醒。

### `_ensure_lock_watchdog_started() -> None`

懒启动：第一次有人 ``_watched_write_lock`` 才把 daemon 起来。

### `_watched_write_lock(rwlock: ReadWriteLock, label: str) -> Generator[None, None, None]`

``rwlock.write_lock()`` 的 deadlock-aware 包装。

## 类

### `class TaskStatus`

任务状态枚举（StrEnum 使其与纯字符串完全兼容）

### `class Task`

任务数据结构：task_id, prompt, predefined_options, status, result

#### 方法

##### `get_remaining_time(self, now_monotonic: float | None = None) -> int`

计算剩余倒计时（使用单调时间）。

##### `get_deadline_monotonic(self) -> float`

获取截止时间的单调时间戳

##### `is_expired(self) -> bool`

检查任务是否已超时

##### `extend_deadline(self, seconds: int) -> tuple[bool, str | None]`

延长任务的 auto-resubmit 倒计时。

``typing_max_extends`` 非 ``None`` 表示输入期延长：用户还在输入时
页面每次给倒计时 +60 s，次数记在 ``typing_extends_used``、上限是这个参数，
不占 ``max_extends`` 的手动配额、也不计入 ``extends_used``。``None``（默认）
就是手动延长，行为和以前完全一样。

以前两种延长共用 3 次手动配额：配额用完后页面仍按"输入中不提交"一直等，
而后端在最终截止后 ``BACKEND_BUFFER`` 秒就关掉任务；
用户还在打字，任务却没了，随后提交得到 404。输入延长必须保留一个上限
（配额原本的作用就是不让任务被无限挂住），只是上限要大到正常输入碰不到。
其余校验（已完成 / 已冻结 / 秒数范围）一视同仁。

##### `freeze_deadline(self) -> tuple[bool, str | None]`

把 auto-resubmit 倒计时关死（``auto_resubmit_timeout`` 置 0），页面不再自动回复。

只影响前端倒计时；MCP 端 ``backend_wait``（见 ``docs/configuration.zh-CN.md``）
不变。冻结后 ``remaining_time`` 为 0，服务端仍会在 backend 时限到点时结束任务。
Web UI 与 VS Code 面板不暴露冻结按钮；``POST /api/tasks/<id>/freeze`` 供脚本与 API 调用。

冻结只是这一个任务的设置，和创建时显式传 timeout 一样，所以同时把
``auto_resubmit_timeout_explicit`` 置 True。否则配置热更新
（``update_auto_resubmit_timeout_for_all``）会把新的默认倒计时写回已冻结的任务。
被拒绝的冻结（已冻结、已完成）什么也不改。

### `class TaskQueue`

任务队列管理器（线程安全）。

``_lock`` 为 ReadWriteLock：多读并发，读写、写写互斥。不要嵌套获取：
持着读锁再取写锁会死锁。
``_persist`` 与 ``_trigger_status_change`` 在写锁外调用。

#### 方法

##### `__init__(self, max_tasks: int = 10, persist_path: str | None = None)`

初始化任务队列

##### `clear_all_tasks(self) -> int`

清理所有任务（重置队列）

##### `add_task(self, task_id: str, prompt: str, predefined_options: list[str] | None = None, auto_resubmit_timeout: int = AUTO_RESUBMIT_TIMEOUT_DEFAULT, predefined_options_defaults: list[bool] | None = None, feedback_placeholder: str | None = None, header_label: str | None = None, auto_resubmit_timeout_explicit: bool = False, loop_id: str | None = None, loop_objective: str | None = None, loop_phase: str | None = None, success_criteria: str | None = None, iteration_label: str | None = None, prompt_images: Sequence[PromptImage | None] = ()) -> bool`

添加任务，无活动任务时自动激活。

未回答的任务已有 ``max_tasks`` 个，或者这个 ID 已在队列里（包括回答过、还没被清理的），
就拒绝并返回 ``False``。已完成的任务不占 ``max_tasks`` 名额。

##### `get_task(self, task_id: str) -> Task | None`

获取指定任务

##### `get_all_tasks(self) -> list[Task]`

获取所有任务列表

##### `get_first_incomplete_task(self) -> Task | None`

Return the first non-completed task in insertion order.

##### `has_tasks(self) -> bool`

Return whether the queue currently contains any task.

##### `get_all_tasks_with_stats(self) -> tuple[list[Task], dict[str, int]]`

单次 read_lock 内同时拿 task list + stats，专门给 ``/api/tasks`` 用。

单次 ``read_lock`` 内同时返回任务列表与各状态计数，保证列表与 stats 同一快照；
一趟 ``values`` 循环完成，避免二次遍历。

##### `update_auto_resubmit_timeout_for_all(self, auto_resubmit_timeout: int) -> int`

更新未完成任务的 auto_resubmit_timeout（已完成的任务和自己指定过倒计时的任务不动）

倒计时有变的任务各触发一次状态回调（锁外，``old_status`` 与 ``new_status`` 均为
当前状态，见 ``extend_task_deadline``）。配置热更新走此路径，否则 SSE 客户端要等
30 s 兜底轮询才会看到新倒计时。

##### `get_active_task(self) -> Task | None`

获取当前活动任务

##### `extend_task_deadline(self, task_id: str, seconds: int) -> tuple[bool, str | None, int, int]`

在写锁内调用 ``Task.extend_deadline``。

成功后锁外 ``_persist``（``auto_resubmit_timeout`` 会写入快照）。``typing_max_extends``
原样下传；返回的 ``extends_used`` 只计手动延长。成功后锁外触发同状态回调
（``task_changed``，``old_status == new_status``），让 SSE 客户端立刻重读倒计时。

##### `freeze_task_deadline(self, task_id: str) -> tuple[bool, str | None, int]`

在写锁内调用 ``Task.freeze_deadline``（见 ``Task.freeze_deadline`` 语义）。

成功后锁外 ``_persist`` 并触发同状态回调（见 ``extend_task_deadline``）。

##### `set_active_task(self, task_id: str) -> bool`

手动切换活动任务

##### `complete_task(self, task_id: str, result: dict[str, Any]) -> bool`

记下任务的答案并标记为延迟删除：第一个答案算数。

返回 ``True`` 表示这次调用收下了答案；``False`` 表示没收下：任务不存在，或者已经
已有答案（忽略重复提交）。已完成是终态（``set_active_task`` 也不会再激活）：
答案和 ``completed_at``（保留计时从它算起）都不再改动，也不再发状态事件。原来
再来一个答案会覆盖第一个、让保留计时重新开始，可智能体通常早已按状态事件取走
第一个，后来的那个只留在 Web UI 里，提交它的页面还报“已提交”。判断在写锁里做，
同时到达的两个答案恰好有一个被收下。

##### `get_loops_snapshot(self) -> list[dict[str, Any]]`

获取 loop 台账快照 + 各 loop 当前在队列中的活跃轮次。

##### `remove_task(self, task_id: str) -> bool`

移除任务（立即删除）

##### `clear_completed_tasks(self) -> int`

清理所有已完成的任务（立即删除）

##### `cleanup_completed_tasks(self, age_seconds: int = 10) -> int`

清理超过指定时间的已完成任务（后台清理）

##### `cleanup_completed_tasks_throttled(self, age_seconds: int = 10, throttle_seconds: float = 30.0) -> int`

节流版 cleanup，用于 hot path（如 GET /api/tasks）的兜底调用。

##### `stop_cleanup(self) -> None`

停止后台清理线程

##### `get_task_count(self) -> dict[str, int]`

返回各状态任务计数（单趟分桶）。

##### `register_status_change_callback(self, callback: Callable[[str, str | None, str], None]) -> None`

注册任务状态变更回调函数

##### `unregister_status_change_callback(self, callback: Callable[[str, str | None, str], None]) -> None`

取消注册任务状态变更回调函数
