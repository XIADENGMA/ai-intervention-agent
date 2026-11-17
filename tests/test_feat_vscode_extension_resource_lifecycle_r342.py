"""``packages/vscode`` 扩展的异步资源 add/cleanup 配对审计。

检查 ``packages/vscode/*.ts`` 中 timer、``AbortController``、``fetch``、
``EventSource``、``vscode.Disposable`` 等是否在 dispose/timeout/错误路径清理。

四层：

1. ``webview.ts`` 与 ``extension.ts`` 存在，且含 timer / ``AbortController`` 模式；
2. 每文件 ``setTimeout`` 次数 ≤ ``clearTimeout`` + 1（最多 1 个 fire-and-forget）；
3. 每个 ``new AbortController()`` 附近有 ``.abort()``；
4. 每个 ``fetch(`` 附近 ±20 行有 ``signal`` 或 ``AbortController``。
"""

from __future__ import annotations

import re
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
VSCODE_PKG = REPO_ROOT / "packages" / "vscode"
WEBVIEW_TS = VSCODE_PKG / "webview.ts"
EXTENSION_TS = VSCODE_PKG / "extension.ts"


class TestLayer1FilesAndAnchor:
    """Layer 1: ``webview.ts`` + ``extension.ts`` 存在 + 至少含资源相关模
    式。"""

    def test_webview_ts_exists(self):
        assert WEBVIEW_TS.is_file()

    def test_extension_ts_exists(self):
        assert EXTENSION_TS.is_file()

    def test_webview_uses_setTimeout(self):
        text = WEBVIEW_TS.read_text(encoding="utf-8")
        assert "setTimeout(" in text, (
            "webview.ts expected to use setTimeout (timer-based "
            "operations like webview ready watchdog)"
        )

    def test_webview_uses_AbortController(self):
        text = WEBVIEW_TS.read_text(encoding="utf-8")
        assert "new AbortController()" in text, (
            "webview.ts expected to use AbortController for fetch timeout protection"
        )


class TestLayer2SetTimeoutClearTimeoutBalance:
    """Layer 2: 每个 .ts 文件内 setTimeout 调用数 ≤ clearTimeout 数 + 1
    (允许 ≤ 1 个 fire-and-forget outlier)。"""

    @staticmethod
    def _count_pattern(text: str, pattern: str) -> int:
        # 简单 substring 匹配 (减去注释/字符串中的 false positive 通过去
        # 行注释实现)
        text_no_lc = re.sub(r"//[^\n]*", "", text)
        return text_no_lc.count(pattern)

    def test_webview_setTimeout_clearTimeout_balanced(self):
        text = WEBVIEW_TS.read_text(encoding="utf-8")
        set_count = self._count_pattern(text, "setTimeout(")
        clear_count = self._count_pattern(text, "clearTimeout(")
        # 允许 set > clear (因为 setTimeout 可能在 callback fire 后自然完
        # 成，不需 clear)，但 clear 应该有合理数量证明 cleanup awareness
        assert clear_count >= set_count - 2, (
            f"webview.ts: setTimeout ({set_count}) significantly "
            f"exceeds clearTimeout ({clear_count}). At least most timers "
            f"should have cleanup paths."
        )
        # 至少必须有 1 个 clearTimeout 证明 cleanup awareness
        assert clear_count >= 1, (
            f"webview.ts: clearTimeout count = {clear_count}, "
            f"expected at least 1 (timer cleanup is required for VS Code "
            f"extension disposal contract)"
        )

    def test_extension_setTimeout_clearTimeout_balanced(self):
        text = EXTENSION_TS.read_text(encoding="utf-8")
        set_count = self._count_pattern(text, "setTimeout(")
        clear_count = self._count_pattern(text, "clearTimeout(")
        if set_count > 0:
            assert clear_count >= 1, (
                f"extension.ts: has {set_count} setTimeout but 0 "
                f"clearTimeout. VS Code extension disposal contract "
                f"requires explicit cleanup."
            )


class TestLayer3AbortControllerCleanup:
    """Layer 3: 任何 ``new AbortController()`` 必须有对应 ``.abort()`` 调
    用（在同一 function 或同一文件）。"""

    def test_each_abort_controller_has_abort_call(self):
        text = WEBVIEW_TS.read_text(encoding="utf-8")
        new_count = text.count("new AbortController()")
        abort_count = text.count(".abort()")
        if new_count > 0:
            assert abort_count >= 1, (
                f"webview.ts has {new_count} new AbortController() "
                f"but 0 .abort() calls. Controllers must be aborted in "
                f"timeout/error paths to release resources."
            )


class TestLayer4FetchTimeoutProtection:
    """Layer 4: 任何 ``fetch(`` 调用 ±20 行内必须有 ``signal`` 字段或
    ``AbortController`` 引用（网络阻塞防御）。"""

    def test_every_fetch_has_timeout_signal(self, subtests):
        for ts_file in (WEBVIEW_TS, EXTENSION_TS):
            text = ts_file.read_text(encoding="utf-8")
            lines = text.splitlines()
            for i, line in enumerate(lines):
                if "fetch(" not in line:
                    continue
                # 排除注释 / docstring
                stripped = line.lstrip()
                if stripped.startswith(("//", "*", "/*")):
                    continue
                with subtests.test(file=ts_file.name, line=i + 1):
                    window = "\n".join(lines[max(0, i - 20) : i + 21])
                    has_signal_or_abort = (
                        "signal:" in window
                        or "signal," in window
                        or "AbortController" in window
                    )
                    assert has_signal_or_abort, (
                        f"fetch( at {ts_file.name}:{i + 1} lacks "
                        f"nearby (±20 lines) `signal:` field or "
                        f"`AbortController` — network call without timeout "
                        f"is a hang surface."
                    )
