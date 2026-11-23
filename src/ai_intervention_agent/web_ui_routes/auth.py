"""Token wall Mixin: the hook that asks clients from outside for the API token, and the sign-in route.

The rules are in ``web_ui_auth``. A Web UI that listens on a loopback address needs no token. One
that listens on any other address (``0.0.0.0``, a LAN address) answers every request from a client
that is not on this computer with ``401`` until the client shows ``network_security.api_token``
(a header, or the cookie from ``POST /api/session``). A client is on this computer when it comes
from a loopback address, or, on a Web UI that listens on every address, from an address of one of
this computer's network cards. Files that every installation serves in the same way and the two
health routes stay open. Every other route is behind the wall, also a route that is added later.
"""

from __future__ import annotations

import math
from collections.abc import Callable
from typing import TYPE_CHECKING

from flask import Response, g, jsonify, make_response, render_template, request
from flask.typing import ResponseReturnValue

from ai_intervention_agent.enhanced_logging import EnhancedLogger
from ai_intervention_agent.web_ui_auth import (
    SESSION_SECONDS,
    SignInFailures,
    bind_host_is_loopback,
    bind_host_is_wildcard,
    carries_forwarding_headers,
    configured_api_token,
    credentials_match,
    extract_presented_token,
    is_loopback_address,
    is_public_path,
    session_cookie_matches,
    session_cookie_name,
    session_cookie_value,
    token_matches,
    typed_token_matches,
)
from ai_intervention_agent.web_ui_routes._request_body import require_json_object
from ai_intervention_agent.web_ui_security import get_config, is_network_card_address

if TYPE_CHECKING:
    from flask import Flask

    from ai_intervention_agent.web_ui_rate_limiter import WebUiLimiterProtocol

logger = EnhancedLogger(__name__)

_REFUSALS: dict[str, str] = {
    "token_required": (
        "This Web UI listens beyond this computer, so it needs the API token. "
        "Send it in the header 'Authorization: Bearer <token>' or 'X-API-Token: <token>', "
        "or sign in on the page."
    ),
    "invalid_token": "The API token is not right.",
    "too_many_attempts": "Too many wrong tokens from this address. Wait {wait} seconds.",
}

# A Web UI that listens on every address answers on ``127.0.0.1``, so this computer can make the token
# with the route. A Web UI that listens on one address does not answer there (and a request to that
# address counts as a client from outside), so the token goes into the file.
_NOT_SET_ON_EVERY_ADDRESS = (
    "This Web UI listens beyond this computer, but network_security.api_token is not set, "
    "so it refuses every client except this computer. On this computer, run: "
    "curl -X POST http://127.0.0.1:{port}/api/system/rotate-api-token"
)
_NOT_SET_ON_ONE_ADDRESS = (
    "This Web UI listens on {host}, but network_security.api_token is not set, "
    "so it refuses every client. That includes the MCP server on this computer, "
    "which connects to {host}. Set api_token under [network_security] in config.toml "
    "to a text of at least 16 characters. The change applies within about 2 seconds."
)


def refuse(error: str, *, host: str, port: int, wait_seconds: int = 0) -> Response:
    """The answer to a client that may not pass: a sign-in page for a browser, JSON otherwise.

    ``too_many_attempts`` is ``429`` with ``Retry-After``; every other ``error`` is ``401`` with
    ``WWW-Authenticate``. Neither is cached. ``host`` and ``port`` are where the Web UI listens.
    """
    status = 429 if error == "too_many_attempts" else 401
    on_every_address = bind_host_is_wildcard(host)
    if request.method in ("GET", "HEAD") and not request.path.startswith("/api/"):
        response = make_response(
            render_template(
                "sign_in.html",
                token_configured=error != "token_not_configured",
                can_make_token_here=on_every_address,
                port=port,
                wait_seconds=wait_seconds,
            )
        )
        response.headers["Content-Type"] = "text/html; charset=utf-8"
    else:
        if error == "token_not_configured":
            template = (
                _NOT_SET_ON_EVERY_ADDRESS
                if on_every_address
                else _NOT_SET_ON_ONE_ADDRESS
            )
        else:
            template = _REFUSALS[error]
        message = template.format(host=host, port=port, wait=wait_seconds)
        response = jsonify({"success": False, "error": error, "message": message})
    response.status_code = status
    response.headers["Cache-Control"] = "no-store"
    if status == 401:
        response.headers["WWW-Authenticate"] = 'Bearer realm="ai-intervention-agent"'
    if wait_seconds:
        response.headers["Retry-After"] = str(wait_seconds)
    return response


class AuthRoutesMixin:
    """令牌墙：``before_request`` 钩子 + 登录路由 ``POST /api/session``，由 WebFeedbackUI 通过 MRO 继承。"""

    if TYPE_CHECKING:
        app: Flask
        limiter: WebUiLimiterProtocol
        host: str
        port: int
        _sign_in_failures: SignInFailures

        def _proxy_says_https(self) -> bool: ...

    def _remote_clients_need_token(self) -> bool:
        """Does this Web UI listen beyond this computer? Then clients from outside need the token."""
        return not bind_host_is_loopback(self.host)

    def _client_is_on_this_computer(self, client: str) -> bool:
        """Is ``client``, the address of the request that runs now, a person or program on this computer?

        A loopback address says so. A Web UI that listens on every address (``0.0.0.0``, ``::``)
        also says so for an address of one of this computer's network cards. A browser that
        opens ``http://ai.local:8081`` or ``http://<LAN address>:8081`` on this computer arrives
        from that address, and a computer on the network cannot send from it. Two limits keep
        this narrow:

        * A Web UI that listens on one address does not count the cards. A program on this
          computer and a reverse proxy on this computer look the same there, so it keeps the
          strict reading: only loopback is this computer.
        * A request that comes from an address that is not loopback and carries a header that a
          reverse proxy adds (``X-Forwarded-For``, ``Forwarded``, ``X-Real-IP``) is a visitor of
          that proxy. A proxy that connects to the loopback address is the trusted proxy of
          ``trusted_proxy_hops``: the client is the visitor that it names, as before.
        * A request from a proxy on this computer that carries proxy headers but no usable
          ``X-Forwarded-For`` does not say who the visitor is (``visitor_is_hidden``). The
          connection address is the proxy's, so it is not this computer, whatever the address.

        The routes that start programs or change the log level (``system.py``) keep asking for a
        loopback address or the token. They do not use this method.
        """
        if g.get("visitor_is_hidden", False):
            return False
        if is_loopback_address(client):
            return True
        if not bind_host_is_wildcard(self.host):
            return False
        # ``check_ip_and_generate_nonce`` keeps the address of the connection in ``g``.
        connected_from = g.get("connection_ip", "")
        if not is_loopback_address(connected_from) and carries_forwarding_headers(
            request.headers.keys()
        ):
            return False
        return is_network_card_address(client)

    def _configured_api_token(self) -> str:
        """The token from the configuration; ``""`` when it is not set (or too short)."""
        return configured_api_token(get_config)

    def _check_token_wall_at_startup(self) -> None:
        """Tell the operator, once, what the wall does to other devices."""
        if not self._remote_clients_need_token():
            return
        if self._configured_api_token():
            also = (
                "（在本机用 ai.local 或本机的网卡地址打开，也算本机）"
                if bind_host_is_wildcard(self.host)
                else ""
            )
            logger.info(
                f"Web UI 监听 {self.host}，不在本机的访问者要先出示 network_security.api_token{also}"
            )
            return
        if bind_host_is_wildcard(self.host):
            fix = (
                "要让其他设备使用，请在本机运行："
                f"curl -X POST http://127.0.0.1:{self.port}/api/system/rotate-api-token"
            )
        else:
            fix = (
                f"这台电脑上的 MCP 服务连的是 {self.host}，也在其中。"
                "请在 config.toml 的 [network_security] 下把 api_token 设成至少 16 个字符的文本，"
                "约 2 秒后生效。"
            )
        logger.warning(
            f"Web UI 监听 {self.host}，不只本机能连上，但 network_security.api_token 没有设置。"
            f"除本机外，所有设备都会收到 401。{fix}"
        )

    def _wait_for(self, client: str) -> int:
        """Whole seconds that ``client`` must wait after too many wrong tokens; ``0`` if none."""
        return math.ceil(self._sign_in_failures.wait_seconds(client))

    def _check_remote_client(self, client: str) -> Response | None:
        """``None`` lets the request through; a ``Response`` refuses it."""
        configured = self._configured_api_token()
        if not configured:
            logger.warning_once(
                "token-wall-no-token",
                f"拒绝来自 {client} 的请求：监听地址不只本机，但 network_security.api_token 没有设置",
            )
            return refuse("token_not_configured", host=self.host, port=self.port)
        wait = self._wait_for(client)
        if wait:
            return refuse(
                "too_many_attempts",
                host=self.host,
                port=self.port,
                wait_seconds=wait,
            )
        presented = extract_presented_token(request.headers)
        if presented and token_matches(configured, presented):
            self._sign_in_failures.clear(client)
            return None
        cookie = request.cookies.get(session_cookie_name(self.port), "")
        if session_cookie_matches(configured, cookie):
            return None
        if not presented:
            logger.debug(
                f"拒绝来自 {client} 的请求：没有令牌（{request.method} {request.path}）"
            )
            return refuse("token_required", host=self.host, port=self.port)
        self._sign_in_failures.record_failure(client)
        logger.warning(
            f"拒绝来自 {client} 的请求：API token 不对（{request.method} {request.path}）"
        )
        return refuse("invalid_token", host=self.host, port=self.port)

    def _open_stream_guard(self) -> Callable[[], bool] | None:
        """For a stream that stays open: a function that asks if the client may still read it.

        The hook checks the token once, when a request starts. A stream lasts for hours, so it
        would go on after the token was changed. Call this inside the request. It returns
        ``None`` when the wall does not apply to this client. Otherwise it returns a function
        that checks what the client showed when the stream started against the token that is
        configured now. Call that function before each send; the stream ends when it says no.
        """
        client = g.get("client_ip", "")
        if not self._remote_clients_need_token() or self._client_is_on_this_computer(
            client
        ):
            return None
        header_token = extract_presented_token(request.headers)
        cookie = request.cookies.get(session_cookie_name(self.port), "")

        def may_continue() -> bool:
            configured = self._configured_api_token()
            return bool(configured) and credentials_match(
                configured, header_token, cookie
            )

        return may_continue

    def _setup_auth_routes(self) -> None:
        self._sign_in_failures = SignInFailures()

        @self.app.before_request
        def require_token_from_remote_clients() -> ResponseReturnValue | None:
            if request.method == "OPTIONS" or not self._remote_clients_need_token():
                return None
            # ``check_ip_and_generate_nonce`` runs first and keeps the visitor's address
            # (the one behind a local reverse proxy, not the proxy) in ``g.client_ip``.
            client = g.get("client_ip", "")
            if is_public_path(request.path) or self._client_is_on_this_computer(client):
                return None
            return self._check_remote_client(client)

        @self.app.route("/api/session", methods=["POST"])
        @self.limiter.limit("30 per minute")
        def sign_in() -> ResponseReturnValue:
            """登录：用 API token 换一个浏览器会话 cookie
            ---
            tags:
              - System
            description: |
              Web UI 监听本机以外的地址时，不在本机的浏览器要先登录：登录页把用户输入的
              ``network_security.api_token`` 发到这里，对了就写入会话 cookie
              （HttpOnly、``SameSite=Lax``，30 天；连接是 HTTPS，或本机上结束 TLS 的反向代理发了
              ``X-Forwarded-Proto: https`` 时还带 ``Secure``）。cookie 的值是令牌的 HMAC，不是令牌；
              换一个新令牌，所有浏览器的登录立刻失效：下一个请求被拒绝，
              已经打开的事件流在下一个事件时结束。同一个来源地址 60 秒内给错 10 次，
              之后要等一会儿。脚本不用这条路由，直接带请求头 ``Authorization: Bearer <token>``
              或 ``X-API-Token: <token>``。
            consumes:
              - application/json
            parameters:
              - in: body
                name: body
                required: true
                schema:
                  type: object
                  required: [token]
                  properties:
                    token:
                      type: string
                      description: 令牌，也就是 ``network_security.api_token`` 的值（首尾空白会被去掉）
            responses:
              200:
                description: 令牌正确，响应带 ``Set-Cookie``
                schema:
                  type: object
                  properties:
                    status:
                      type: string
                      enum: [success]
              400:
                description: 请求体不是 JSON 对象
                schema:
                  type: object
                  properties:
                    status:
                      type: string
                      enum: [error]
                    error:
                      type: string
                      enum: [invalid_json, invalid_body]
              401:
                description: 令牌不对（含没给 ``token``），或服务器没有设置 ``api_token``
                schema:
                  type: object
                  properties:
                    success:
                      type: boolean
                      enum: [false]
                    error:
                      type: string
                      enum: [invalid_token, token_not_configured]
                    message:
                      type: string
              429:
                description: 这个来源地址给错的次数太多，响应头 ``Retry-After`` 是要等的秒数
                schema:
                  type: object
                  properties:
                    success:
                      type: boolean
                      enum: [false]
                    error:
                      type: string
                      enum: [too_many_attempts]
                    message:
                      type: string
            """
            typed = require_json_object().get("token")
            configured = self._configured_api_token()
            if not configured:
                return refuse("token_not_configured", host=self.host, port=self.port)
            client = g.get("client_ip", "")
            wait = self._wait_for(client)
            if wait:
                return refuse(
                    "too_many_attempts",
                    host=self.host,
                    port=self.port,
                    wait_seconds=wait,
                )
            if not isinstance(typed, str) or not typed_token_matches(configured, typed):
                self._sign_in_failures.record_failure(client)
                logger.warning(f"拒绝来自 {client} 的登录：API token 不对")
                return refuse("invalid_token", host=self.host, port=self.port)
            self._sign_in_failures.clear(client)
            response = jsonify({"status": "success"})
            response.set_cookie(
                session_cookie_name(self.port),
                session_cookie_value(configured),
                max_age=SESSION_SECONDS,
                httponly=True,
                samesite="Lax",
                secure=request.is_secure or self._proxy_says_https(),
                path="/",
            )
            response.headers["Cache-Control"] = "no-store"
            return response
