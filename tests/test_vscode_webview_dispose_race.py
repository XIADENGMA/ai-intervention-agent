"""webview.ts updateServerUrl must compare this._view to the captured view in finally.

After dispose during preload, stale finally must not set webview.html or arm a new ready timer.
The guard must appear before _armWebviewReadyTimer.
"""

from __future__ import annotations

import re
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
WEBVIEW_TS = REPO_ROOT / "packages" / "vscode" / "webview.ts"


def _read_webview_ts() -> str:
    assert WEBVIEW_TS.exists(), f"webview.ts 缺失：{WEBVIEW_TS}"
    return WEBVIEW_TS.read_text(encoding="utf-8")


def _extract_update_server_url_body() -> str:
    """从 ``webview.ts`` 提取 ``updateServerUrl`` 函数体的源码片段。

    用一个简单的"找到声明 → 平衡 brace 计数"扫描器；TS AST 工具
    （ts-morph / babel-parser）会引入 npm dep，这条单测不值得换那
    种重量级方案。
    """
    text = _read_webview_ts()
    # 找到 ``updateServerUrl(serverUrl: string): void {`` 这一行
    m = re.search(r"updateServerUrl\s*\([^)]*\)\s*:\s*void\s*\{", text)
    assert m, "webview.ts 找不到 ``updateServerUrl`` 方法签名"
    start = m.end() - 1  # ``{`` 的位置

    # brace 平衡扫描，找配对的 ``}``
    depth = 0
    for idx in range(start, len(text)):
        ch = text[idx]
        if ch == "{":
            depth += 1
        elif ch == "}":
            depth -= 1
            if depth == 0:
                return text[start : idx + 1]
    raise AssertionError("``updateServerUrl`` 方法体 brace 不平衡，无法提取函数体")


# ---------------------------------------------------------------------------
# 1. Guard 存在性 lock
# ---------------------------------------------------------------------------

GUARD_PATTERN = re.compile(
    r"if\s*\(\s*this\._view\s*!==\s*view\s*\)\s*return",
)


def test_dispose_race_guard_present_in_update_server_url() -> None:
    """``updateServerUrl`` 的 finally 须含 ``if (this._view !== view) return``。

    无此行时，dispose 后 stale finally 可能新建 ready timer 并打出误报 ``webview.ready_timeout``。
    """
    body = _extract_update_server_url_body()
    matches = GUARD_PATTERN.findall(body)
    assert matches, (
        "webview.ts::updateServerUrl 的 finally 缺少 dispose-race guard"
        " ``if (this._view !== view) return``。"
        " 缺失会导致 webview dispose 后 stale ``_preloadResources`` finally"
        " 仍然给已 disposed view 赋 HTML + 创建新的 setTimeout，"
        " 2.5 s 后写一条 false-positive ``webview.ready_timeout`` warning"
        " 日志，污染 Output channel 干扰 CSP/script 故障排查。"
    )


# ---------------------------------------------------------------------------
# 2. Guard 顺序 lock：必须在 ready timer 创建之前
# ---------------------------------------------------------------------------


def test_dispose_race_guard_precedes_ready_timer_in_finally() -> None:
    """guard 必须出现在 ``_armWebviewReadyTimer(`` 调用之前。

    load-bearing 不变量：guard 须在创建 timer 之前。一旦
    stale 退出生效，新 timer 不会被创建，dispose 已经 cancel 的
    timer 不会"再生"。如果 guard 跑到 arm 之后，false-positive
    日志的 race 会原地复活。
    """
    body = _extract_update_server_url_body()
    guard_match = GUARD_PATTERN.search(body)
    assert guard_match, (
        "guard 缺失（详细见 test_dispose_race_guard_present_in_update_server_url）"
    )
    arm_match = re.search(r"\b_armWebviewReadyTimer\s*\(", body)
    assert arm_match, (
        "updateServerUrl 应当调用 _armWebviewReadyTimer（_webviewReadyTimer 创建）"
    )
    assert guard_match.start() < arm_match.start(), (
        "dispose-race guard 必须出现在 ``_armWebviewReadyTimer`` 之前；"
        " 当前 guard 在它之后等于"
        " 没修，stale finally 仍会创建 false-positive timer。"
    )


# ---------------------------------------------------------------------------
# 3. Reverse lock：guard 必须挂在 ``_preloadResources`` 的 finally 里，
#    不能是其他位置（比如挪到 try 块入口或被注释掉）
# ---------------------------------------------------------------------------


def test_dispose_race_guard_inside_preload_resources_finally() -> None:
    """guard 必须落在 ``_preloadResources(...).catch(...).finally(() => {`` 的
    block 里，而不是飘在 ``updateServerUrl`` 顶层。

    refactor 风险：若有人把 guard "提前"到方法顶部"早 return"，
    dispose 后调用 ``updateServerUrl`` 会被外层 ``if (this._view &&
    this._view.webview)`` 已经挡住（dispose 后 ``_view = null``），
    顶部 guard 是 dead code，但 finally 里 stale callback 仍
    会在原 view 还存在 / dispose 进行中等微秒级 race 触发；finally
    里的 guard 才是 race-correct 位置。
    """
    body = _extract_update_server_url_body()
    # 找 ``_preloadResources()`` 之后 ``.finally(() => {`` 开始位置；
    # 中间允许多行 ``.catch(() => {})`` chaining
    finally_start = re.search(
        r"_preloadResources\s*\(\s*\)[\s\S]*?\.finally\s*\(\s*\(\s*\)\s*=>\s*\{",
        body,
    )
    assert finally_start, (
        "找不到 ``_preloadResources(...).finally(() => {`` —— 调用结构变了，"
        " 本测试需要同步更新"
    )
    finally_block_start = finally_start.end()

    # brace 平衡扫到 finally 的 ``}``
    depth = 1
    finally_block_end = -1
    for idx in range(finally_block_start, len(body)):
        ch = body[idx]
        if ch == "{":
            depth += 1
        elif ch == "}":
            depth -= 1
            if depth == 0:
                finally_block_end = idx
                break
    assert finally_block_end > 0, "finally 块 brace 不平衡"
    finally_body = body[finally_block_start:finally_block_end]
    assert GUARD_PATTERN.search(finally_body), (
        "dispose-race guard 必须落在 ``_preloadResources(...).finally(() => {...})``"
        " 里；落在外层等同于没修复 race。"
    )


# ---------------------------------------------------------------------------
# 4. ready timer 必须仍然在 finally 里被创建，且 timer 本体仍然写 warning
#    （防御 over-fix：guard 把 timer 误删的可能）
# ---------------------------------------------------------------------------


def _extract_arm_ready_timer_body() -> str:
    text = _read_webview_ts()
    m = re.search(r"_armWebviewReadyTimer\s*\([^)]*\)\s*:\s*void\s*\{", text)
    assert m, "webview.ts 找不到 ``_armWebviewReadyTimer`` 方法签名"
    start = m.end() - 1
    depth = 0
    for idx in range(start, len(text)):
        ch = text[idx]
        if ch == "{":
            depth += 1
        elif ch == "}":
            depth -= 1
            if depth == 0:
                return text[start : idx + 1]
    raise AssertionError("``_armWebviewReadyTimer`` 方法体 brace 不平衡")


def test_ready_timer_still_armed_for_ready_timeout_observability() -> None:
    """guard 引入后，``updateServerUrl`` 仍然必须创建 ready timer，且 timer 本体
    在页面没上报 ``ready`` 时仍须写 ``webview.ready_timeout`` warning。这是
    "webview script 真没起来"时的观测点，不能因为加 guard 顺手把它删掉。
    """
    body = _extract_update_server_url_body()
    assert re.search(r'_armWebviewReadyTimer\s*\(\s*"serverUrl_changed"\s*\)', body), (
        'updateServerUrl 应当仍调用 ``_armWebviewReadyTimer("serverUrl_changed")``。'
        " dispose race guard 只应让 stale finally 跳过这一段，不能删掉可观测性。"
    )
    timer = _extract_arm_ready_timer_body()
    assert re.search(
        r"setTimeout\s*\(\s*\(\s*\)\s*=>\s*\{[\s\S]*?\}\s*,\s*WEBVIEW_READY_TIMEOUT_MS\s*\)",
        timer,
    ), "``_armWebviewReadyTimer`` 应当用 WEBVIEW_READY_TIMEOUT_MS 创建 setTimeout"
    assert '"webview.ready_timeout"' in timer, (
        "timer 本体应当写 ``webview.ready_timeout`` 事件"
    )


def test_ready_timer_has_a_single_creation_site() -> None:
    """两处 resolve / updateServerUrl 各自内联一份 timer 时，可见性判断只改了一处就会
    让另一处继续误报；timer 与它的日志必须只在 ``_armWebviewReadyTimer`` 里出现一次。
    """
    text = _read_webview_ts()
    assert len(re.findall(r"_webviewReadyTimer\s*=\s*setTimeout\s*\(", text)) == 1
    assert text.count('"webview.ready_timeout"') == 1


# ---------------------------------------------------------------------------
# 5. ``view`` 变量必须在 finally 之前 capture（这是 guard 比较的对象）
# ---------------------------------------------------------------------------


def test_view_captured_before_preload_finally() -> None:
    """``const view = this._view`` 必须在 ``_preloadResources()`` 调用之前；
    这样 finally 比较的 ``view`` 是"调用 updateServerUrl 那一刻的 view"，
    跟 finally fire 时刻的 ``this._view`` 比较才能正确识别 dispose。

    如果 ``view`` 在 finally 里现取，那它跟 ``this._view`` 永远相等，
    guard 永远是 falsy。
    """
    body = _extract_update_server_url_body()
    capture_match = re.search(r"const\s+view\s*=\s*this\._view\b", body)
    preload_match = re.search(r"_preloadResources\s*\(\s*\)", body)
    assert capture_match, "updateServerUrl 应当含 ``const view = this._view`` capture"
    assert preload_match, "updateServerUrl 应当调用 ``_preloadResources()``"
    assert capture_match.start() < preload_match.start(), (
        "``const view = this._view`` 必须早于 ``_preloadResources()`` 调用；"
        " capture 跑到 finally 里等于没 capture，guard 退化成 ``this._view !== this._view``"
        " 永远 false，race 复活。"
    )
