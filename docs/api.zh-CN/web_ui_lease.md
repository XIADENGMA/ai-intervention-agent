# web_ui_lease

> 英文 signature-only 版本（仅函数 / 类签名速查）：[`docs/api/web_ui_lease.md`](../api/web_ui_lease.md)

Leases: how the Web UI knows that an MCP process still uses it.

An MCP process takes a lease when it starts to use the Web UI. It renews the lease every few
seconds and gives it back when it exits. A process that dies cannot give anything back. For that
case a lease ends by itself when nobody renews it in time. So the book of leases stays correct
after ``kill -9``, after a crash, and when a host kills the whole process group.

A Web UI that the MCP server starts with ``--exit-when-unused`` exits when no lease is alive any
more. A Web UI that a person starts by hand never exits by itself.

This module needs nothing but the standard library. It holds the book of leases and the rule for
when to exit. The routes are in ``web_ui_routes.lease``. ``WebFeedbackUI`` runs the loop that
applies the rule.

## 函数

### `watch_until_unused(book: LeaseBook, stop: threading.Event, on_unused: Callable[[], bool | None]) -> None`

Call ``on_unused`` when ``book.should_exit()`` turns true. Run this in a daemon thread.

Return after a call that did not answer ``False``. An answer of ``False`` means that the call
declined to exit because a lease came alive in the meantime. The loop then goes on, so that
the Web UI still leaves when that lease ends. Return without a call when ``stop`` is set first.

## 类

### `class TooManyLeases`

The book holds ``MAX_LEASES`` live leases and the holder is new.

### `class LeaseBook`

The leases that MCP processes hold on this Web UI.

``clock`` must be monotonic. The wall clock jumps when a person changes the time, and a jump
must not end a lease. A sleep of the computer is a second kind of jump. The monotonic clock
stops during a sleep on macOS and Linux, and it runs on in Windows. ``forgive_a_frozen_gap``
makes the Windows case behave like the others: every process was frozen, so no process
missed a renewal.

#### 方法

##### `__init__(self) -> None`

##### `renew(self, holder: str) -> int`

Start or extend the lease of ``holder``. Return how many leases are alive.

Raises ``TooManyLeases`` when ``holder`` is new and the book is full.

##### `release(self, holder: str) -> tuple[bool, int]`

End the lease of ``holder``. Return ``(was_alive, leases_left)``.

A holder that has no live lease changes nothing. Only a process that holds a lease can
end it, and so only such a process can make the Web UI exit.

##### `live_count(self) -> int`

How many leases are alive now.

##### `forgive_a_frozen_gap(self) -> bool`

Start every live lease again when the clock ran on while this process was frozen.

The watcher calls this at the start of each check. When more than ``FROZEN_GAP_SECONDS``
passed since the last call, the computer slept. The MCP processes slept too, so none of
them missed a renewal. Return whether a gap was forgiven.

##### `should_exit(self) -> bool`

Whether no lease has been alive for long enough that the Web UI should exit.

A Web UI that never had a lease waits ``startup_grace`` seconds: the MCP process that
started it takes its lease a moment after the port opens. After that, the Web UI waits
``exit_grace`` seconds from the end of the last lease. This gives a restarting MCP
process time to arrive before the Web UI leaves.
