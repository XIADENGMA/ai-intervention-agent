"""Leases: how the Web UI knows that an MCP process still uses it.

An MCP process takes a lease when it starts to use the Web UI. It renews the lease every few
seconds and gives it back when it exits. A process that dies cannot give anything back. For that
case a lease ends by itself when nobody renews it in time. So the book of leases stays correct
after ``kill -9``, after a crash, and when a host kills the whole process group.

A Web UI that the MCP server starts with ``--exit-when-unused`` exits when no lease is alive any
more. A Web UI that a person starts by hand never exits by itself.

This module needs nothing but the standard library. It holds the book of leases and the rule for
when to exit. The routes are in ``web_ui_routes.lease``. ``WebFeedbackUI`` runs the loop that
applies the rule.
"""

from __future__ import annotations

__all__ = [
    "CHECK_INTERVAL_SECONDS",
    "FROZEN_GAP_SECONDS",
    "HOLDER_PATTERN",
    "MAX_LEASES",
    "LeaseBook",
    "TooManyLeases",
    "watch_until_unused",
]

import re
import threading
import time
from collections.abc import Callable
from typing import Final

from ai_intervention_agent.runtime_constants import (
    WEB_UI_EXIT_GRACE_SECONDS,
    WEB_UI_LEASE_TTL_SECONDS,
    WEB_UI_STARTUP_GRACE_SECONDS,
)

HOLDER_PATTERN: Final = re.compile(r"[A-Za-z0-9_-]{8,64}")
"""What a holder name looks like. Each MCP process makes up a random one."""

MAX_LEASES: Final = 256
"""Most leases alive at one time. The Web UI refuses a new holder beyond this."""

CHECK_INTERVAL_SECONDS: Final = 2.0
"""How often ``watch_until_unused`` applies the rule, in seconds."""

FROZEN_GAP_SECONDS: Final = 15.0
"""A silence between two checks that is longer than this means the process was frozen, not idle.
The watcher checks every ``CHECK_INTERVAL_SECONDS``, so a longer silence is a sleep of the computer."""


class TooManyLeases(Exception):
    """The book holds ``MAX_LEASES`` live leases and the holder is new."""


class LeaseBook:
    """The leases that MCP processes hold on this Web UI.

    ``clock`` must be monotonic. The wall clock jumps when a person changes the time, and a jump
    must not end a lease. A sleep of the computer is a second kind of jump. The monotonic clock
    stops during a sleep on macOS and Linux, and it runs on in Windows. ``forgive_a_frozen_gap``
    makes the Windows case behave like the others: every process was frozen, so no process
    missed a renewal.
    """

    def __init__(
        self,
        *,
        ttl: float = WEB_UI_LEASE_TTL_SECONDS,
        clock: Callable[[], float] = time.monotonic,
    ) -> None:
        self._ttl = ttl
        self._clock = clock
        self._lock = threading.Lock()
        self._alive_until: dict[str, float] = {}
        # The moment the book last had no live lease. Before the first lease, this is the
        # moment the book was made.
        self._unused_since = clock()
        self._ever_leased = False
        self._last_check = clock()

    def renew(self, holder: str) -> int:
        """Start or extend the lease of ``holder``. Return how many leases are alive.

        Raises ``TooManyLeases`` when ``holder`` is new and the book is full.
        """
        with self._lock:
            now = self._clock()
            self._drop_ended(now)
            if holder not in self._alive_until and len(self._alive_until) >= MAX_LEASES:
                raise TooManyLeases(f"{MAX_LEASES} leases are alive")
            self._alive_until[holder] = now + self._ttl
            self._ever_leased = True
            return len(self._alive_until)

    def release(self, holder: str) -> tuple[bool, int]:
        """End the lease of ``holder``. Return ``(was_alive, leases_left)``.

        A holder that has no live lease changes nothing. Only a process that holds a lease can
        end it, and so only such a process can make the Web UI exit.
        """
        with self._lock:
            now = self._clock()
            self._drop_ended(now)
            was_alive = self._alive_until.pop(holder, None) is not None
            if was_alive and not self._alive_until:
                self._unused_since = now
            return was_alive, len(self._alive_until)

    def live_count(self) -> int:
        """How many leases are alive now."""
        with self._lock:
            self._drop_ended(self._clock())
            return len(self._alive_until)

    def forgive_a_frozen_gap(self) -> bool:
        """Start every live lease again when the clock ran on while this process was frozen.

        The watcher calls this at the start of each check. When more than ``FROZEN_GAP_SECONDS``
        passed since the last call, the computer slept. The MCP processes slept too, so none of
        them missed a renewal. Return whether a gap was forgiven.
        """
        with self._lock:
            now = self._clock()
            gap, self._last_check = now - self._last_check, now
            if gap <= FROZEN_GAP_SECONDS:
                return False
            for holder in self._alive_until:
                self._alive_until[holder] = now + self._ttl
            self._unused_since = max(self._unused_since, now)
            return True

    def should_exit(
        self,
        *,
        exit_grace: float = WEB_UI_EXIT_GRACE_SECONDS,
        startup_grace: float = WEB_UI_STARTUP_GRACE_SECONDS,
    ) -> bool:
        """Whether no lease has been alive for long enough that the Web UI should exit.

        A Web UI that never had a lease waits ``startup_grace`` seconds: the MCP process that
        started it takes its lease a moment after the port opens. After that, the Web UI waits
        ``exit_grace`` seconds from the end of the last lease. This gives a restarting MCP
        process time to arrive before the Web UI leaves.
        """
        with self._lock:
            now = self._clock()
            self._drop_ended(now)
            if self._alive_until:
                return False
            grace = exit_grace if self._ever_leased else startup_grace
            return now - self._unused_since >= grace

    def _drop_ended(self, now: float) -> None:
        """Forget the leases that nobody renewed in time. The caller holds the lock."""
        ended = [h for h, until in self._alive_until.items() if until <= now]
        if not ended:
            return
        last_end = max(self._alive_until[h] for h in ended)
        for holder in ended:
            del self._alive_until[holder]
        if not self._alive_until:
            self._unused_since = max(self._unused_since, last_end)


def watch_until_unused(
    book: LeaseBook,
    stop: threading.Event,
    on_unused: Callable[[], bool | None],
    *,
    interval: float = CHECK_INTERVAL_SECONDS,
) -> None:
    """Call ``on_unused`` when ``book.should_exit()`` turns true. Run this in a daemon thread.

    Return after a call that did not answer ``False``. An answer of ``False`` means that the call
    declined to exit because a lease came alive in the meantime. The loop then goes on, so that
    the Web UI still leaves when that lease ends. Return without a call when ``stop`` is set first.
    """
    while not stop.wait(interval):
        book.forgive_a_frozen_gap()
        if book.should_exit() and on_unused() is not False:
            return
