"""静态资源路由 Mixin：字体、图标、音频、CSS、JS、Lottie、favicon。"""

from __future__ import annotations

import mimetypes
from pathlib import Path
from typing import TYPE_CHECKING, Final

from flask import abort, request, send_from_directory
from flask.typing import ResponseReturnValue

from ai_intervention_agent.enhanced_logging import EnhancedLogger

if TYPE_CHECKING:
    from flask import Flask
    from flask.wrappers import Response

    from ai_intervention_agent.web_ui_rate_limiter import WebUiLimiterProtocol

logger = EnhancedLogger(__name__)


# Web 字体的 Content-Type（RFC 8081）。Flask 的 ``send_from_directory`` 用 ``mimetypes``
# 按扩展名查类型；Python 3.13 及更早自带的表里没有 ``.woff`` / ``.woff2``，只能靠主机的
# ``mime.types``（``/etc/mime.types`` 等），精简的 Linux 镜像里没有这个文件，MathJax 的字体
# 就会被当成 ``application/octet-stream`` 发出去。在这里登记，类型就不再取决于主机。
_FONT_MIME_TYPES: tuple[tuple[str, str], ...] = (
    (".woff", "font/woff"),
    (".woff2", "font/woff2"),
)


def _register_font_mime_types() -> None:
    """登记 Web 字体的 Content-Type（幂等；主机的 mime.types 里写了别的，也以这里为准）。"""
    for extension, mime_type in _FONT_MIME_TYPES:
        mimetypes.add_type(mime_type, extension)


_register_font_mime_types()


# 压缩副本的协商集中在下面几个函数里，所有 ``serve_*`` 路由共用。客户端支持 ``br``
# 且有 ``.br`` 副本就发 ``.br``；否则支持 ``gzip`` 且有 ``.gz`` 副本就发 ``.gz``；
# 都不行（包括 ``Accept-Encoding: identity``）就发原文件。


def _parse_accept_encoding(req_obj: object | None = None) -> set[str]:
    """解析 ``Accept-Encoding`` 头，返回客户端支持的编码集合（小写）。

    不严格做 q 值排序；大多数现实客户端要么列了 ``br, gzip``（默认偏好按
    顺序），要么用 ``*`` 占位；少数 ``q=0`` 表示「明确拒绝」时我们也尊重
    （``gzip;q=0`` 表示不要 gzip）。
    """

    src = req_obj if req_obj is not None else request
    headers = getattr(src, "headers", None)
    if headers is None:
        return set()
    accept = headers.get("Accept-Encoding", "")
    if not accept:
        return set()

    accepted: set[str] = set()
    for raw_token in accept.split(","):
        token = raw_token.strip()
        if not token:
            continue

        if ";" in token:
            name_part, _, params = token.partition(";")
            name = name_part.strip().lower()
            qval = 1.0
            for param in params.split(";"):
                pp = param.strip().lower()
                if pp.startswith("q="):
                    try:
                        qval = float(pp[2:])
                    except ValueError:
                        qval = 1.0
                    break
            if qval > 0:
                accepted.add(name)
        else:
            accepted.add(token.lower())
    return accepted


def _client_accepts_gzip(req_obj: object | None = None) -> bool:
    """客户端是否支持 gzip（向后兼容 wrapper）。

    新代码优先用 :func:`_parse_accept_encoding`；保留本函数以免外部
    fork 仍 ``import`` 旧名。
    """
    encs = _parse_accept_encoding(req_obj)
    return "gzip" in encs or "*" in encs


def _client_accepts_brotli(req_obj: object | None = None) -> bool:
    """客户端是否支持 Brotli。"""
    encs = _parse_accept_encoding(req_obj)
    return "br" in encs or "*" in encs


COPY_MTIME_SLACK_SECONDS: Final = 10.0
"""副本（``.min`` 文件、``.br`` 和 ``.gz`` 文件）可以比源文件旧多少秒，仍算新鲜。

安装器把 wheel 里的文件一个个写出来，``uv`` 还并行写，每个文件的 mtime 是它自己的写入时刻。
全新安装后，约三分之一的副本比源文件旧几毫秒（实测最多 71 ms，全部文件的写入时刻相差不到
0.1 s）。这不是源文件改过。10 s 远大于安装抖动，又远小于开发者改一个文件后再重新加载页面所需
的时间。
"""


def copy_is_stale(copy_mtime: float, source_mtime: float) -> bool:
    """副本是否比它的源文件旧得超过 ``COPY_MTIME_SLACK_SECONDS``。

    副本比源文件新，或只旧一点（安装器写文件的先后），都算新鲜。过期的副本不能用：开发者改了
    源文件、没有重新生成副本时，页面要拿到源文件，而不是旧字节。
    """
    return source_mtime - copy_mtime > COPY_MTIME_SLACK_SECONDS


def _send_with_optional_gzip(
    directory: Path,
    filename: str,
    *,
    mimetype: str | None = None,
) -> Response:
    """``send_from_directory`` 的 Brotli/gzip 协商版本。

    协商优先级：
    1. 客户端支持 ``br`` 且 ``directory / (filename + '.br')`` 存在且不过期 → 服务 ``.br``；
    2. 客户端支持 ``gzip`` 且 ``directory / (filename + '.gz')`` 存在且不过期 → 服务 ``.gz``；
    3. 否则退化到 ``send_from_directory(directory, filename)``。

    过期的判断见 :func:`copy_is_stale`：副本比源文件旧得超过 10 s 才算过期。

    Content-Type 始终是原文件的 ``mimetype``；实际发 ``.br`` / ``.gz`` 时用
    ``Content-Encoding`` 标明压缩。所有响应带 ``Vary: Accept-Encoding``。

    函数名仍含 ``gzip``（历史上只支持 gzip）；实现已覆盖 br 与 gzip，
    为避免破坏调用方未改名。

    每个请求只解析一次 ``Accept-Encoding``，在同一 request 内复用结果。
    """
    br_filename = filename + ".br"
    gz_filename = filename + ".gz"
    br_path = directory / br_filename
    gz_path = directory / gz_filename
    accepted_encodings = _parse_accept_encoding()
    accepts_brotli = "br" in accepted_encodings or "*" in accepted_encodings
    accepts_gzip = "gzip" in accepted_encodings or "*" in accepted_encodings

    def _compressed_is_fresh(compressed_path: Path, source_path: Path) -> bool:
        try:
            return not copy_is_stale(
                compressed_path.stat().st_mtime, source_path.stat().st_mtime
            )
        except OSError:
            return False

    source_path = directory / filename

    response: Response | None = None
    try:
        if (
            accepts_brotli
            and br_path.is_file()
            and _compressed_is_fresh(br_path, source_path)
        ):
            response = send_from_directory(
                str(directory), br_filename, mimetype=mimetype
            )
            response.headers["Content-Encoding"] = "br"
        elif (
            accepts_gzip
            and gz_path.is_file()
            and _compressed_is_fresh(gz_path, source_path)
        ):
            response = send_from_directory(
                str(directory), gz_filename, mimetype=mimetype
            )
            response.headers["Content-Encoding"] = "gzip"
    except OSError:
        response = None

    if response is None:
        response = send_from_directory(str(directory), filename, mimetype=mimetype)

    existing_vary = response.headers.get("Vary", "")
    if "Accept-Encoding" not in existing_vary:
        response.headers["Vary"] = (
            f"{existing_vary}, Accept-Encoding".lstrip(", ")
            if existing_vary
            else "Accept-Encoding"
        )

    return response


class StaticRoutesMixin:
    """提供静态资源路由（字体、图标、manifest、离线页、声音、CSS、JS、service worker、语言包、动画、favicon），由 WebFeedbackUI 通过 MRO 继承。"""

    if TYPE_CHECKING:
        app: Flask
        limiter: WebUiLimiterProtocol
        _project_root: Path

        def _get_minified_file(
            self, directory: str | Path, filename: str, extension: str
        ) -> str: ...

    def _setup_static_routes(self) -> None:
        # 顺序有要求：flask-compress 在 ``__init__`` 里先注册，Flask 按注册的反序执行
        # ``after_request``，所以这个钩子在 flask-compress 之前运行。
        @self.app.after_request
        def _close_file_when_response_ends(response: Response) -> Response:
            """文件响应结束时一定关闭它的文件。

            ``send_from_directory`` 返回的响应，body 里握着一个打开的文件。flask-compress
            压缩这类响应时会换掉 body，原 body 的 ``close`` 就没人调用了：文件要等垃圾回收才
            关闭，开发模式下 Python 会报 ``ResourceWarning``。这里提前把关闭动作挂到响应上，
            响应结束时，不管 body 换没换，文件都会关闭。重复关闭一个文件是安全的。
            """
            close = getattr(response.response, "close", None)
            if response.direct_passthrough and callable(close):
                response.call_on_close(close)
            return response

        @self.app.route("/fonts/<filename>")
        @self.limiter.exempt
        def serve_fonts(filename: str) -> ResponseReturnValue:
            """提供字体文件的静态资源路由

            功能说明：
                安全地提供fonts目录下的字体文件（woff、woff2、ttf等）。

            参数说明：
                filename: 字体文件名（URL路径参数）

            返回值：
                字体文件的二进制内容（font/woff、font/woff2 等 MIME 类型）

            频率限制：
                - 已豁免（静态资源不做限流，避免首屏加载被 429 影响）

            注意事项：
                - 仅允许 ``.woff / .woff2 / .ttf / .otf / .eot /
                  .ttc`` 六种字体扩展名（与 ``/sounds/`` ``.mp3/.wav/.ogg``
                  / ``/static/lottie/`` ``.json`` / ``/static/locales/``
                  ``.json`` 的白名单防御同构）。意图：
                  ``send_from_directory`` 仅防路径穿越，没有"只暴露字体"
                  的语义保证；如果将来 ``fonts/`` 目录被误放入 ``.txt``
                  README、``.bak`` backup、``.tmp`` 临时文件，扩展名白名
                  单能继续把它们关在 404 后面，避免意外信息泄露。
                - 使用send_from_directory防止路径遍历攻击
                - 文件名自动清理，不支持../ 等危险路径
            """
            if not filename or not str(filename).lower().endswith(
                (".woff", ".woff2", ".ttf", ".otf", ".eot", ".ttc")
            ):
                abort(404)
            fonts_dir = self._project_root / "fonts"
            return send_from_directory(str(fonts_dir), filename)

        @self.app.route("/icons/<filename>")
        @self.limiter.exempt
        def serve_icons(filename: str) -> ResponseReturnValue:
            """提供图标文件的静态资源路由

            功能说明：
                安全地提供icons目录下的图标文件（ico、png、svg等）。

            参数说明：
                filename: 图标文件名（URL路径参数）

            返回值：
                图标文件的二进制内容（image/x-icon、image/png等MIME类型）

            频率限制：
                - 已豁免（静态资源不做限流，避免首屏加载被 429 影响）

            注意事项：
                - 仅允许 ``.png / .ico / .svg / .webmanifest /
                  .jpg / .jpeg / .gif`` 七种图像 + manifest 扩展名（与
                  ``/sounds/`` ``/static/lottie/`` ``/static/locales/`` 同构
                  的白名单防御）。意图：
                  ``send_from_directory`` 仅防路径穿越，没有"只暴露图标
                  / manifest"的语义保证；如果将来 ``icons/`` 目录被误放
                  入 README / backup / tmp 文件，白名单兜底防止意外信息
                  泄露。``manifest.webmanifest`` 单独有 ``/manifest.webmanifest``
                  路由，但通过 ``/icons/manifest.webmanifest`` 直接拉也是
                  现役支持模式（见 ``icons/manifest.webmanifest``）。
                - 使用send_from_directory防止路径遍历攻击
                - 文件名自动清理，不支持../ 等危险路径
            """
            if not filename or not str(filename).lower().endswith(
                (".png", ".ico", ".svg", ".webmanifest", ".jpg", ".jpeg", ".gif")
            ):
                abort(404)
            icons_dir = self._project_root / "icons"
            return send_from_directory(str(icons_dir), filename)

        @self.app.route("/manifest.webmanifest")
        @self.limiter.exempt
        def serve_webmanifest() -> ResponseReturnValue:
            """提供 PWA Web App Manifest 文件。

            功能说明：
                返回 ``icons/manifest.webmanifest``，供浏览器在
                ``Add to Home Screen`` / ``Install app`` 时识别应用名、图标
                与启动 URL，是 ai.local 等域名安装为 PWA 后图标显示正确的关键。

            返回值：
                manifest 文件内容（application/manifest+json MIME 类型）。

            频率限制：
                - 已豁免：浏览器仅在 PWA 安装/检测时拉取，几乎不产生流量。
            """
            icons_dir = self._project_root / "icons"
            response = send_from_directory(
                str(icons_dir),
                "manifest.webmanifest",
                mimetype="application/manifest+json",
            )
            response.headers["Cache-Control"] = "public, max-age=3600"
            return response

        @self.app.route("/offline.html")
        @self.limiter.exempt
        def serve_offline_html() -> ResponseReturnValue:
            """提供 PWA 离线兜底页。

            返回 ``templates/offline.html``。Service Worker 在 ``install`` 时
            预缓存此页；导航 fetch 失败时返回它，替代浏览器默认网络错误页。
            页面沿用主界面主题 token。文案用主界面存下的语言，没存就用浏览器语言
            （en / zh-CN / zh-TW）。含重连按钮、每 5s 后台 ping 与 ``online`` 监听，
            恢复后自动 reload。

            响应 ``Cache-Control: public, max-age=600``。限流已豁免。
            相关测试：``tests/test_feat_mining9_pwa_offline.py``。
            """
            from flask import render_template

            response = self.app.make_response(render_template("offline.html"))
            response.headers["Cache-Control"] = "public, max-age=600"
            response.headers["Content-Type"] = "text/html; charset=utf-8"
            return response

        @self.app.route("/sounds/<filename>")
        @self.limiter.exempt
        def serve_sounds(filename: str) -> ResponseReturnValue:
            """提供音频文件的静态资源路由

            功能说明：
                安全地提供sounds目录下的音频文件（mp3、wav、ogg）。

            参数说明：
                filename: 音频文件名（URL路径参数）

            返回值：
                音频文件的二进制内容（audio/mpeg、audio/wav等MIME类型）

            频率限制：
                - 已豁免（静态资源不做限流，避免首屏加载被 429 影响）

            注意事项：
                - 仅允许 .mp3 / .wav / .ogg 三种扩展名（与 ``/static/lottie/``
                  的白名单同构）；意图：``send_from_directory`` 仅防路径穿越，
                  没有"只暴露音频"的语义保证；如果将来 ``sounds/`` 目录被
                  误放入 ``.json`` 配置 / ``.txt`` README，扩展名白名单
                  能继续把它们关在 404 后面，避免意外信息泄露。
                - 使用send_from_directory防止路径遍历攻击
                - 文件名自动清理，不支持../ 等危险路径
                - 音频文件较大，注意带宽占用
            """
            if not filename or not str(filename).lower().endswith(
                (".mp3", ".wav", ".ogg")
            ):
                abort(404)

            sounds_dir = self._project_root / "sounds"
            return send_from_directory(str(sounds_dir), filename)

        @self.app.route("/static/css/<filename>")
        @self.limiter.exempt
        def serve_css(filename: str) -> ResponseReturnValue:
            """提供CSS文件的静态资源路由

            功能说明：
                安全地提供static/css目录下的CSS样式文件。

            参数说明：
                filename: CSS文件名（URL路径参数）

            返回值：
                CSS文件内容（text/css MIME类型）

            缓存（与 ``add_security_headers`` ``after_request`` hook 对齐；hook 优先）：
                - 无 ``?v=``：1 天
                - 带 ``?v=``：1 年 immutable

            压缩版本：
                - 自动检测并优先使用 .min.css 压缩版本
                - 如果请求 main.css，优先返回 main.min.css（如存在）

            频率限制：
                - 已豁免（静态资源不做限流，避免首屏加载/MathJax 等资源被 429 影响）

            注意事项：
                - 使用send_from_directory防止路径遍历攻击
                - CSP 的 ``style-src`` 含 ``'self'``，同源 CSS 文件不需要 nonce
                - 使用版本号参数实现缓存失效控制
            """
            css_dir = self._project_root / "static" / "css"

            actual_filename = self._get_minified_file(css_dir, filename, ".css")

            # 同名 ``.gz`` / ``.br`` 由 ``_send_with_optional_gzip`` 按 Accept-Encoding 协商。

            response = _send_with_optional_gzip(
                css_dir, actual_filename, mimetype="text/css"
            )

            if request.args.get("v"):
                response.headers["Cache-Control"] = (
                    "public, max-age=31536000, immutable"
                )
            else:
                response.headers["Cache-Control"] = "public, max-age=86400"

            return response

        @self.app.route("/static/js/<filename>")
        @self.limiter.exempt
        def serve_js(filename: str) -> ResponseReturnValue:
            """提供JavaScript文件的静态资源路由

            功能说明：
                安全地提供static/js目录下的JavaScript脚本文件。

            参数说明：
                filename: JavaScript文件名（URL路径参数）

            返回值：
                JavaScript文件内容（application/javascript MIME类型）

            缓存（与 ``add_security_headers`` hook 对齐；hook 优先）：
                - 无 ``?v=``：1 天
                - 带 ``?v=``：1 年 immutable

            压缩版本：
                - 自动检测并优先使用 .min.js 压缩版本
                - 如果请求 multi_task.js，优先返回 multi_task.min.js（如存在）

            频率限制：
                - 已豁免（静态资源不做限流，避免首屏加载/MathJax 等资源被 429 影响）

            注意事项：
                - 使用send_from_directory防止路径遍历攻击
                - CSP 的 ``script-src`` 含 ``'self'``，同源 JS 文件不需要 nonce（nonce 只给页面里的内联脚本）
                - 使用版本号参数实现缓存失效控制
            """
            js_dir = self._project_root / "static" / "js"

            actual_filename = self._get_minified_file(js_dir, filename, ".js")

            response = _send_with_optional_gzip(
                js_dir, actual_filename, mimetype="application/javascript"
            )

            if request.args.get("v"):
                response.headers["Cache-Control"] = (
                    "public, max-age=31536000, immutable"
                )
            else:
                response.headers["Cache-Control"] = "public, max-age=86400"

            return response

        @self.app.route("/notification-service-worker.js")
        @self.limiter.exempt
        def serve_notification_service_worker() -> ResponseReturnValue:
            """提供通知 service worker，并允许其控制整个站点作用域。"""
            js_dir = self._project_root / "static" / "js"
            response = send_from_directory(
                str(js_dir), "notification-service-worker.js"
            )
            response.headers["Cache-Control"] = "no-cache, no-store, must-revalidate"
            response.headers["Service-Worker-Allowed"] = "/"
            return response

        @self.app.route("/static/locales/<filename>")
        @self.limiter.exempt
        def serve_locales(filename: str) -> ResponseReturnValue:
            """提供 i18n 语言包 JSON 文件。

            专路由以便 gzip/br 协商（默认 ``static_folder`` 不走协商）。
            白名单：仅 ``.json``。缓存与 ``/static/js/``、``/static/css/`` 相同：
            有 ``?v=`` 为 1 年 immutable，否则 1 天。
            """
            if not filename or not str(filename).lower().endswith(".json"):
                abort(404)

            locales_dir = self._project_root / "static" / "locales"
            response = _send_with_optional_gzip(
                locales_dir, filename, mimetype="application/json"
            )

            if request.args.get("v"):
                response.headers["Cache-Control"] = (
                    "public, max-age=31536000, immutable"
                )
            else:
                response.headers["Cache-Control"] = "public, max-age=86400"
            return response

        @self.app.route("/static/lottie/<filename>")
        @self.limiter.exempt
        def serve_lottie(filename: str) -> ResponseReturnValue:
            """提供 Lottie 动画 JSON 文件的静态资源路由

            功能说明：
                安全地提供 static/lottie 目录下的 Lottie 动画 JSON 文件。
                主要用于"无有效内容"页面的嫩芽/沙漏等动画资源加载。

            参数说明：
                filename: 动画 JSON 文件名（URL 路径参数）

            返回值：
                JSON 文件内容（application/json MIME 类型）

            频率限制：
                - 已豁免（静态资源不做限流，避免首屏加载时因 429 退化到 emoji）

            注意事项：
                - 仅允许 .json 文件，避免意外暴露其他类型文件
                - 使用 send_from_directory 防止路径遍历攻击
                - 缓存策略由 after_request 统一设置（/static/lottie/ 默认 30 天）
            """
            if not filename or not str(filename).lower().endswith(".json"):
                abort(404)

            lottie_dir = self._project_root / "static" / "lottie"

            return _send_with_optional_gzip(
                lottie_dir, filename, mimetype="application/json"
            )

        @self.app.route("/favicon.ico")
        @self.limiter.exempt
        def favicon() -> ResponseReturnValue:
            """返回 ``icons/icon.ico``（``image/x-icon``）。

            禁用缓存以便图标更新立刻生效。限流已豁免。
            """
            icons_dir = self._project_root / "icons"
            icon_path = icons_dir / "icon.ico"
            logger.debug(f"Favicon请求 - 图标目录: {icons_dir}")
            logger.debug(f"Favicon请求 - 图标文件: {icon_path}")
            logger.debug(f"Favicon请求 - 文件存在: {icon_path.exists()}")

            response = send_from_directory(str(icons_dir), "icon.ico")
            response.headers["Content-Type"] = "image/x-icon"
            response.headers["Cache-Control"] = "no-cache, no-store, must-revalidate"
            response.headers["Pragma"] = "no-cache"
            response.headers["Expires"] = "0"
            return response

        # Flask's own ``/static/<path:filename>`` endpoint answers every static
        # URL the routes above do not take: the nested ones, i.e. the MathJax
        # fonts (``/static/js/output/chtml/fonts/woff-v2/``), the TeX extensions
        # (``/static/js/input/tex/extensions/``) and ``/static/locales/_pseudo/``.
        # It is a static resource like the rest, so it gets the same exemption
        # from the default limits ("10 per second"): a formula that needs a
        # dozen fonts and extensions asks for them all within one second, and
        # every answer past the tenth was a 429 (the font simply never loaded).
        builtin_static = self.app.view_functions.get("static")
        if builtin_static is not None:
            self.limiter.exempt(builtin_static)
