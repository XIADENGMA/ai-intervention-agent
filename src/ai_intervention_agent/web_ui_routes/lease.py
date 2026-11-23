"""Lease route Mixin: how an MCP process tells the Web UI that it still uses it.

The rules for the leases are in ``web_ui_lease``. This module holds the two routes, and the
thread that makes a Web UI exit when no lease is alive any more.
"""

from __future__ import annotations

import threading
from typing import TYPE_CHECKING

from flask import jsonify
from flask.typing import ResponseReturnValue

from ai_intervention_agent.enhanced_logging import EnhancedLogger
from ai_intervention_agent.web_ui_lease import (
    HOLDER_PATTERN,
    TooManyLeases,
    watch_until_unused,
)
from ai_intervention_agent.web_ui_routes._request_body import require_json_object

if TYPE_CHECKING:
    from flask import Flask

    from ai_intervention_agent.web_ui_lease import LeaseBook
    from ai_intervention_agent.web_ui_rate_limiter import WebUiLimiterProtocol

logger = EnhancedLogger(__name__)

_EXIT_DELAY_SECONDS = 0.5
"""Time between the answer to a release and the exit, so that the answer reaches the caller."""

_LIMIT = "600 per minute"
"""Requests per minute and client address for each route. One MCP process renews six times a
minute, so this leaves room for about a hundred of them on one computer. A refused renewal is a
lease that may end."""


class LeaseRoutesMixin:
    """提供 2 个租约路由（续租、释放）和“无人使用就退出”的监视线程，由 WebFeedbackUI 通过 MRO 继承。"""

    if TYPE_CHECKING:
        app: Flask
        limiter: WebUiLimiterProtocol
        exit_when_unused: bool
        _lease_book: LeaseBook
        _lease_monitor: threading.Thread | None
        _lease_monitor_stop: threading.Event

        def shutdown_server(self) -> None: ...

    def _setup_lease_routes(self) -> None:
        @self.app.route("/api/lease", methods=["POST"])
        @self.limiter.limit(_LIMIT)
        def renew_lease() -> ResponseReturnValue:
            """续租：MCP 进程用它告诉 Web UI“我还在用你”
            ---
            tags:
              - System
            description: |
              非幂等但无害：重复调用只是把租约再延长一段时间。MCP 进程每 10 秒调用一次；
              租约 30 秒内没有续租就算结束。以 ``--exit-when-unused`` 启动的 Web UI 在所有
              租约都结束 10 秒后自己退出；手动启动的 Web UI 只记录租约，从不因此退出。
            consumes:
              - application/json
            parameters:
              - in: body
                name: body
                required: true
                schema:
                  type: object
                  required: [holder]
                  properties:
                    holder:
                      type: string
                      pattern: "^[A-Za-z0-9_-]{8,64}$"
                      description: 持有者名。每个 MCP 进程自己随机生成一个，同一进程总用同一个
            responses:
              200:
                description: 租约有效
                schema:
                  type: object
                  properties:
                    status:
                      type: string
                      enum: [ok]
                    leases:
                      type: integer
                      description: 现在有效的租约数（含这一个）
                    exits_when_unused:
                      type: boolean
                      description: 这个 Web UI 是否会在没有租约时自己退出
              400:
                description: 请求体不是 JSON 对象，或 ``holder`` 不合法
                schema:
                  type: object
                  properties:
                    status:
                      type: string
                      enum: [error]
                    error:
                      type: string
                      enum: [invalid_json, invalid_body, invalid_holder]
              503:
                description: 有效租约已满（256 个），且这个持有者是新的
                schema:
                  type: object
                  properties:
                    status:
                      type: string
                      enum: [error]
                    error:
                      type: string
                      enum: [too_many_leases]
            """
            holder = require_json_object().get("holder")
            if not isinstance(holder, str) or not HOLDER_PATTERN.fullmatch(holder):
                return jsonify({"status": "error", "error": "invalid_holder"}), 400
            try:
                leases = self._lease_book.renew(holder)
            except TooManyLeases:
                return jsonify({"status": "error", "error": "too_many_leases"}), 503
            return jsonify(
                {
                    "status": "ok",
                    "leases": leases,
                    "exits_when_unused": self.exit_when_unused,
                }
            )

        @self.app.route("/api/lease/release", methods=["POST"])
        @self.limiter.limit(_LIMIT)
        def release_lease() -> ResponseReturnValue:
            """释放租约：MCP 进程退出前调用
            ---
            tags:
              - System
            description: |
              只有持有有效租约的进程才能结束它；不认识的 ``holder`` 什么都不改。
              以 ``--exit-when-unused`` 启动的 Web UI 在这是最后一个租约时约 0.5 秒后退出
              （期间有新租约出现就不退出）。
            consumes:
              - application/json
            parameters:
              - in: body
                name: body
                required: true
                schema:
                  type: object
                  required: [holder]
                  properties:
                    holder:
                      type: string
                      pattern: "^[A-Za-z0-9_-]{8,64}$"
                      description: 续租时用的持有者名
            responses:
              200:
                description: 已处理
                schema:
                  type: object
                  properties:
                    status:
                      type: string
                      enum: [ok]
                    leases:
                      type: integer
                      description: 释放之后还有效的租约数
                    exiting:
                      type: boolean
                      description: 这次释放是否让 Web UI 开始退出
              400:
                description: 请求体不是 JSON 对象，或 ``holder`` 不合法
                schema:
                  type: object
                  properties:
                    status:
                      type: string
                      enum: [error]
                    error:
                      type: string
                      enum: [invalid_json, invalid_body, invalid_holder]
            """
            holder = require_json_object().get("holder")
            if not isinstance(holder, str) or not HOLDER_PATTERN.fullmatch(holder):
                return jsonify({"status": "error", "error": "invalid_holder"}), 400
            was_alive, left = self._lease_book.release(holder)
            exiting = was_alive and left == 0 and self.exit_when_unused
            if exiting:
                timer = threading.Timer(_EXIT_DELAY_SECONDS, self._exit_if_unused)
                timer.daemon = True
                timer.start()
            return jsonify({"status": "ok", "leases": left, "exiting": exiting})

    def _exit_if_unused(self) -> bool:
        """Shut the Web UI down, unless a lease came alive since the decision. Return whether it did."""
        if self._lease_book.live_count() > 0:
            return False
        logger.info("没有 MCP 进程在用 Web UI，正在退出")
        self.shutdown_server()
        return True

    def _start_lease_monitor(self) -> None:
        """Start the thread that ends a Web UI without leases. Do nothing when it is not armed."""
        if not self.exit_when_unused or self._lease_monitor is not None:
            return
        self._lease_monitor_stop = threading.Event()
        self._lease_monitor = threading.Thread(
            target=watch_until_unused,
            args=(self._lease_book, self._lease_monitor_stop, self._exit_if_unused),
            name="ai-agent-lease-monitor",
            daemon=True,
        )
        self._lease_monitor.start()

    def _stop_lease_monitor(self) -> None:
        """Tell the monitor thread to end."""
        self._lease_monitor_stop.set()
        self._lease_monitor = None
