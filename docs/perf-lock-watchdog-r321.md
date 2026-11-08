# `_LOCK_WATCHDOG_TIMEOUT_S = 30.0` 决策记录 (R321)

**目标**: `_LOCK_WATCHDOG_TIMEOUT_S` 字面量 `30.0` (秒) 是 R315 perf-baseline
锁定 (cycle-32 #A2, 6th perf-baseline app) 的关键常量之一, R321 (cycle-34
#A1) 把背后的设计决策落到独立文档, 让任何提出"改成 10s/60s/300s"的 PR
都能立即看到取舍依据。

R321 是 v3.7 决策三层 (decision-three-layer) pattern 3rd app, 同时让 v3.7
**决策三层 pattern 进入完全工业化** (与 v3.7 三层一致性 pattern 平级)。

---

## 1. 数字本身

```python
# src/ai_intervention_agent/task_queue.py
_LOCK_WATCHDOG_TIMEOUT_S: float = 30.0
"""单次 _watched_write_lock 的 acquire+hold 上限。超过这个时长 watchdog
扫到一次就 dump 全线程栈到 logger.error。"""

_LOCK_WATCHDOG_SCAN_INTERVAL_S: float = 5.0
"""watchdog 扫描周期。_LOCK_WATCHDOG_TIMEOUT_S / _LOCK_WATCHDOG_SCAN_INTERVAL_S
≈ 6：等待超过 30 s 之后的下一次扫描才会 dump，所以真出现 deadlock 时，
最快 30 s、最慢 35 s 就会有 dump 进入日志。"""
```

**类型**: `float` (秒)  
**值**: `30.0`  
**消费者**: `task_queue.py` 里的 `_scan_pending_and_dump_slow()` 拿它和每次
写锁等待的时长比较；`_lock_watchdog_loop()` 每隔 `_LOCK_WATCHDOG_SCAN_INTERVAL_S`
调用它一次

---

## 2. 决策依据 (为什么是 30s 不是 10s / 60s / 300s)

先说清楚量的是什么：`_watched_write_lock` 从线程**请求**写锁起计时，到离开 `with`
块止，等待和持有合在一起。写锁里只做内存操作：`TaskQueue` 的并发契约要求写后副作用
(`_persist` 落盘、`_trigger_status_change` 回调) 在写锁外触发，所以磁盘或回调慢不会
拖长这段时间；`_persist` 取快照时只持有读锁，请求写锁的线程最多多等一个快照。健康时
一次等待加持有是毫秒级，没有哪条正常路径需要几十秒。真超过阈值的只有两类：死锁 (锁不
支持升级，持读锁的线程再请求写锁就是一例)，或持锁线程卡在锁内的调用上。

### 2.1 不能太小 (10s)

- 写锁内有 `logger.info` 这类调用；进程被换出、整机高负载、日志 handler 阻塞，
  都可能让一次正常的持有停顿几秒
- 阈值落在这个量级，就分不清「停顿」和「死锁」：每次误报都要采集全部线程的栈
  (`_capture_all_thread_stacks()`) 并写一条 `logger.error`，误报多了，真死锁的那一条
  就被淹没
- 30s 比任何这类停顿都长一个数量级，到了这个时间还没放掉，就不是停顿

### 2.2 不能太大 (60s、300s)

- 死锁时挂住的是处理请求的线程：页面或 MCP 调用那头一直没有回答，日志是唯一的信号，
  越早越好
- dump 出现在阈值之后的下一次扫描，也就是 30-35s；阈值取 60s 是 60-65s，取 300s 是
  300-305s。服务端等待上限 (`backend_max_wait`) 的默认值是 600s，300s 的阈值意味着
  等了一半才有第一条日志

### 2.3 SCAN_INTERVAL = 5s 的比例

- `_LOCK_WATCHDOG_TIMEOUT_S / _LOCK_WATCHDOG_SCAN_INTERVAL_S = 30/5 = 6`：dump 比
  阈值晚的时间不超过一个扫描周期，也就是阈值的 1/6
- 周期短，daemon 醒得勤，每次要取 `_pending_acquisitions_lock` (每次写锁请求登记
  和注销都要取它)；周期长，dump 更晚。5s 是个两边都不贵的值
- 一条记录只 dump 一次 (`dumped` 标记)，所以这个比例管的是 dump 的延迟，不是重复
  报警；R315 的 meta-lint 要求 `TIMEOUT / SCAN_INTERVAL >= 5`，防止这个延迟比例被改坏

### 2.4 与其他数字的关联

| 名字 | 值 | 与 watchdog 的关系 |
|---|---|---|
| `AUTO_RESUBMIT_TIMEOUT_DEFAULT` (页面倒计时的默认) | 240s | 阈值是它的 1/8，运维比用户更早看到信号 |
| `backend_max_wait` (服务端等待上限的默认) | 600s | 远大于阈值：一次提问的等待主要是人在想，写锁的持有是毫秒级 |
| `_FETCH_RETRY_BACKOFF_S` 总和 | 1.85s | 远小于阈值：重试是网络抖动恢复，和写锁无关 |

---

## 3. 何时 re-tune

考虑改 `_LOCK_WATCHDOG_TIMEOUT_S` 前必须重新评估:

1. **把慢的操作放进写锁**: 现在落盘和状态回调都在写锁外 (见上)。如果哪天某个写锁里
   开始做磁盘、网络或别的外部调用，一次持有的时长会整体右移，30s 可能误报；先考虑把
   它挪出锁，再考虑调阈值
2. **写锁里的内存操作变重**: 例如被遍历的任务数从 `max_tasks` (默认 10) 涨到很大。
   只要持有时长仍在毫秒到秒级，阈值不用动
3. **想更早看到信号**: 阈值只能和误报一起降；先看真实日志里 `waited=` 这一项的分布，
   不要凭感觉改

re-tune 时**必须**: 更新本文档 + R321 invariant baseline + R315
invariant baseline + `task_queue.py` 内 docstring 中的数字提及。

---

## 4. 历史

- **R315 (cycle-32 #A2, 2d75971)**: 引入 ``_LOCK_WATCHDOG_TIMEOUT_S`` 常
  量, 用 perf-baseline pattern 锁定字面量 (6th perf-baseline app)
- **R321 (cycle-34 #A1, 本文档)**: 把数字背后的决策落到独立文档, 用
  decision-three-layer pattern 锁定 "数字 ↔ 决策 ↔ 文档" 三层一致性
  (3rd decision-three-layer app, **v3.7 决策三层 pattern 完全工业化**)

---

## 5. Pattern lineage (decision-three-layer)

- 1st app: **R308** (cr61, 80b8fb4) — CI pytest-xdist `-n 4` benchmark
  decision (`docs/perf-ci-xdist-r308.md`)
- 2nd app: **R314** (cr62, 0a6944e) — `_FETCH_RETRY_BACKOFF_S` retry
  sequence decision (`docs/perf-fetch-retry-backoff-r314.md`)
- **3rd app: R321 (本文档)** — `_LOCK_WATCHDOG_TIMEOUT_S` lock watchdog
  decision

**v3.7 完整工业化** (与 v3.6 全 pattern 同等级别):

| Pattern | 应用次数 | 状态 |
|---|---|---|
| 三层一致性 | 3 (R306+R312+R317) | 工业化 |
| **决策三层** | **3 (R308+R314+R321)** | **工业化 (cr64 R321 新达到)** |
