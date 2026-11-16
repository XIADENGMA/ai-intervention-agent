"""R1096 · Bark 推送的撤回账本：哪个任务的推送发去了哪里，任务结束时该删掉哪几条。

背景
----
Bark 应用能删掉一条已经送达的通知：向同一个服务器再发一条带相同 ``id`` 和 ``delete = "1"`` 的
静默推送，手机上用这个 ``id`` 发出的通知就会从通知中心和应用历史里消失。任务一旦有了答案
（或者超时、被取消），"请回答"的推送就成了过时的提示；留在锁屏上，点进去什么也找不到。

这个模块只管**状态**，不发任何请求：谁发了推送、发去了哪个服务器、任务是不是已经结束、
结束时还要不要补一条删除。真正的 HTTP 请求由 Bark 渠道（``notification_providers``）发。
状态机放在这里，是因为它要在多个线程之间保持一致，而且有几条先后顺序不能错：

- **推送还在发送时任务就结束了**（用户很快就答了，或调用被取消）。这时不能马上发删除：
  删除会先于推送到达服务器，推送随后到达，通知永远留在手机上。记下"要撤回"，由发送推送的
  线程在推送返回之后补发删除（先推、后删，同一个线程里依次发出）。
- **任务结束之后才轮到发推送**（重试计时器、排在线程池里没来得及跑的事件）。不发：
  任务已经没有人在等，发出去的通知从一开始就是过时的。
- **同一个任务的几次发送可以重叠**（上一次发送在线程池里还没返回，重试已经开始）。用计数而不是
  布尔值，最后一个返回的发送才触发补发的删除。
- **配置在任务进行中改了**（换了服务器或设备密钥）。每次发送都记下自己的目的地，
  撤回时对每个可能收到过推送的目的地各发一次删除，而不是只发给最新的那个。

内存是有界的：``SENT_MAX`` 个任务、``ENDED_MAX`` 条"已结束"记忆，后者还有 ``ENDED_TTL_S`` 的
有效期（任务号不会重用，保留一会儿只为了拦住迟到的重试）。没有任何东西写进磁盘，
设备密钥只留在内存里。
"""

from __future__ import annotations

import hashlib
import threading
import time
from collections import OrderedDict
from collections.abc import Callable
from dataclasses import dataclass, field
from typing import Final

PUSH_ID_PREFIX: Final = "aiia-"
"""推送 ``id`` 的前缀：一眼看出是本项目发的，也不会和用户自己用 Bark 发的 ``id`` 撞上。"""

PUSH_ID_DIGITS: Final = 32
"""推送 ``id`` 里取摘要的十六进制位数。前缀加上它一共 37 个字节，远低于 APNs 对 collapse id 的 64 字节上限。"""

SENT_MAX: Final = 256
"""账本里最多同时记着多少个任务（超出时丢掉最老的；它们的推送留在手机上，仅此而已）。"""

ENDED_MAX: Final = 512
"""最多记住多少个已结束的任务号。"""

ENDED_TTL_S: Final = 600.0
"""已结束的任务号记多少秒。只要盖过重试计时器的延迟就够；任务号本身不会重用。"""


def push_id(task_id: str) -> str:
    """任务号 → Bark 推送的 ``id``。

    不直接用任务号：任务号可以由外部调用者给出，长度和字符都不受控；而 ``id`` 要放进 JSON、
    APNs 的 collapse id（最长 64 字节），两个进程算出同一个值也不用互相通气。摘要是确定的，
    所以发送推送的一方和撤回它的一方各自算一遍就得到同一个 ``id``。
    """
    digest = hashlib.sha256(task_id.encode("utf-8", "replace")).hexdigest()
    return PUSH_ID_PREFIX + digest[:PUSH_ID_DIGITS]


@dataclass(frozen=True)
class Target:
    """一次推送的去处：Bark 服务器的推送地址和设备密钥。"""

    url: str
    device_key: str = field(repr=False)


@dataclass
class _Sent:
    """一个任务名下的推送：发去过哪些去处、哪些可能已经送达、有几次发送还在途中。"""

    reached: dict[Target, bool] = field(default_factory=dict)
    sending: int = 0
    retract_requested: bool = False

    def targets_to_delete(self) -> tuple[Target, ...]:
        return tuple(target for target, ok in self.reached.items() if ok)


class RetractionLedger:
    """线程安全的撤回账本，见模块文档。所有方法都只改内存，不做任何 I/O。"""

    def __init__(self, clock: Callable[[], float] = time.monotonic) -> None:
        self._clock = clock
        self._lock = threading.Lock()
        self._sent: OrderedDict[str, _Sent] = OrderedDict()
        self._ended: OrderedDict[str, float] = OrderedDict()

    def _forget_stale(self, now: float) -> None:
        while self._ended:
            task_id, ended_at = next(iter(self._ended.items()))
            if len(self._ended) <= ENDED_MAX and now - ended_at < ENDED_TTL_S:
                return
            del self._ended[task_id]

    def begin(self, task_id: str, target: Target) -> bool:
        """一次发送开始之前调用。返回 ``False`` 表示任务已经结束，不要发。"""
        with self._lock:
            self._forget_stale(self._clock())
            if task_id in self._ended:
                return False
            entry = self._sent.get(task_id)
            if entry is None:
                while len(self._sent) >= SENT_MAX:
                    self._sent.popitem(last=False)
                entry = self._sent[task_id] = _Sent()
            else:
                self._sent.move_to_end(task_id)
            entry.sending += 1
            entry.reached.setdefault(target, False)
            return True

    def finish(
        self, task_id: str, target: Target, *, reached: bool
    ) -> tuple[Target, ...]:
        """一次发送返回之后调用。``reached`` 为真表示推送可能已经到了手机上（成功，或结果不明）。

        返回值是调用者现在就要删除的去处：任务在这次发送途中已经结束，并且这是最后一个
        还在途中的发送。其余情况返回空元组。
        """
        with self._lock:
            entry = self._sent.get(task_id)
            if entry is None:
                return ()
            entry.sending = max(entry.sending - 1, 0)
            if reached:
                entry.reached[target] = True
            if entry.sending or not entry.retract_requested:
                return ()
            del self._sent[task_id]
            return entry.targets_to_delete()

    def retract(self, task_id: str) -> tuple[Target, ...]:
        """任务结束时调用（答了、超时、取消、退出）。返回调用者现在就要删除的去处。

        还有发送在途中时返回空元组：由最后一个返回的 ``finish`` 把去处交出来。
        任务从没发过推送也要记下"已结束"，这样排在后面、还没开始的发送会被 ``begin`` 拦下。
        同一个任务调用多次是安全的，删除只会交出一次。
        """
        with self._lock:
            now = self._clock()
            self._ended[task_id] = now
            self._ended.move_to_end(task_id)
            self._forget_stale(now)
            entry = self._sent.get(task_id)
            if entry is None:
                return ()
            if entry.sending:
                entry.retract_requested = True
                return ()
            del self._sent[task_id]
            return entry.targets_to_delete()
