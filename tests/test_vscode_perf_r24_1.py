"""``webview.ts::_preloadResources`` 并行读取 locale 与静态资源。

须用 ``Promise.all([loadLocale, loadLocale, loadStaticAssets])``，不得串行
``for ... of``。host 侧不再预读 Lottie JSON；保留 ``safeReadTextFile`` 与
``vscode.workspace.fs.readFile`` 双路径。Python 源码守卫锁 TypeScript 契约。
"""

from __future__ import annotations

import re
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
WEBVIEW_TS = REPO_ROOT / "packages" / "vscode" / "webview.ts"


def _read(path: Path) -> str:
    assert path.exists(), f"目标文件缺失：{path}"
    return path.read_text(encoding="utf-8")


def _extract_block_by_brace(text: str, start_idx: int) -> str:
    """从 ``start_idx`` 处的 ``{`` 起做 brace-balance 扫描，返回完整 block。"""
    assert text[start_idx] == "{", (
        f"_extract_block_by_brace 入参 start_idx 必须指向 '{{'，"
        f"实际是 {text[start_idx]!r}"
    )
    depth = 0
    for idx in range(start_idx, len(text)):
        ch = text[idx]
        if ch == "{":
            depth += 1
        elif ch == "}":
            depth -= 1
            if depth == 0:
                return text[start_idx : idx + 1]
    raise AssertionError("brace 不平衡，无法提取 block")


def _extract_preload_resources_body(text: str) -> str:
    """提取 ``_preloadResources`` 函数体（含外层 ``{...}``）。"""
    m = re.search(
        r"private\s+async\s+_preloadResources\s*\(\s*\)\s*:\s*Promise<\s*void\s*>",
        text,
    )
    assert m, "webview.ts 找不到 ``_preloadResources`` 方法定义"
    cursor = m.end()
    while cursor < len(text) and text[cursor] != "{":
        cursor += 1
    assert cursor < len(text), "_preloadResources 签名后找不到 ``{``"
    return _extract_block_by_brace(text, cursor)


# ---------------------------------------------------------------------------
# 1. 串行 ``for ... of`` 循环必须移除
# ---------------------------------------------------------------------------


def test_preload_resources_no_serial_for_of_loop() -> None:
    """``_preloadResources`` 函数体不应再含 ``for (const loc of [...])`` 串行循环。

    pre-fix 是：

        for (const loc of ["en", "zh-CN"]) {
            if (this._cachedLocales[loc]) continue;
            try { ... await vscode.workspace.fs.readFile(...); ... }
        }

    post-fix 必须用 ``Promise.all([loadLocale("en"), loadLocale("zh-CN"),
    loadStaticAssets()])`` 一次性调度，把 critical reads 排到同一 event loop tick。
    """
    text = _read(WEBVIEW_TS)
    body = _extract_preload_resources_body(text)
    assert not re.search(
        r"for\s*\(\s*const\s+loc\s+of\s*\[",
        body,
    ), (
        "_preloadResources 函数体不应再含 ``for (const loc of [...])`` 串行循环；"
        "应使用 ``await Promise.all([loadLocale('en'),"
        " loadLocale('zh-CN'), loadStaticAssets()])`` 一次调度。"
    )


# ---------------------------------------------------------------------------
# 2. 必须用 ``Promise.all`` 并行调度
# ---------------------------------------------------------------------------


def _extract_promise_all_arrays(body: str) -> list[str]:
    """提取 ``Promise.all([...])`` 数组字面量（不含外层方括号）。"""
    out: list[str] = []
    cursor = 0
    while True:
        m = re.search(r"Promise\.all\s*\(\s*\[", body[cursor:])
        if not m:
            return out
        start = cursor + m.end()
        depth = 1
        end_idx = -1
        for idx in range(start, len(body)):
            ch = body[idx]
            if ch == "[":
                depth += 1
            elif ch == "]":
                depth -= 1
                if depth == 0:
                    end_idx = idx
                    break
        assert end_idx > 0, "Promise.all 的 [] 数组括号不平衡"
        out.append(body[start:end_idx])
        cursor = end_idx + 1


def test_preload_resources_uses_promise_all_with_three_branches() -> None:
    """``_preloadResources`` 须 ``await Promise.all``，且数组含 ``loadLocale`` 与 ``loadStaticAssets``。"""
    body = _extract_preload_resources_body(_read(WEBVIEW_TS))
    arrays = _extract_promise_all_arrays(body)
    assert arrays, (
        "_preloadResources 必须含 ``Promise.all([...])``；"
        " 缺它则 4 个 disk read 仍是串行。"
    )
    has_outer = any("loadLocale" in arr and "loadStaticAssets" in arr for arr in arrays)
    assert has_outer, (
        "至少一个 ``Promise.all([...])`` 数组应同时引用 ``loadLocale`` 与 "
        "``loadStaticAssets``（外层调度分支）；当前所有 Promise.all 数组："
        f" {arrays!r}"
    )


def test_preload_resources_load_locale_helper_defined() -> None:
    """函数体内须定义 ``loadLocale`` 局部 async helper。"""
    body = _extract_preload_resources_body(_read(WEBVIEW_TS))
    assert re.search(
        r"const\s+loadLocale\s*=\s*async\s*\(\s*loc\s*:\s*string\s*\)\s*"
        r":\s*Promise<\s*void\s*>",
        body,
    ), (
        "_preloadResources 函数体应当定义 "
        "``const loadLocale = async (loc: string): Promise<void> => {...}`` "
        "helper"
    )


def test_preload_resources_load_static_assets_helper_defined() -> None:
    """``loadStaticAssets`` 只内联 ``activity-icon.svg``；Lottie 由 webview 按需 fetch。"""
    body = _extract_preload_resources_body(_read(WEBVIEW_TS))
    assert re.search(
        r"const\s+loadStaticAssets\s*=\s*async\s*\(\s*\)\s*"
        r":\s*Promise<\s*void\s*>",
        body,
    ), (
        "_preloadResources 函数体应当定义 "
        "``const loadStaticAssets = async (): Promise<void> => {...}`` helper"
    )


def test_preload_resources_does_not_host_preload_lottie_json() -> None:
    """host 侧不得再读取 ``lottie/sprout.json`` 或 ``lottieData``。"""
    body = _extract_preload_resources_body(_read(WEBVIEW_TS))
    assert '"lottie", "sprout.json"' not in body
    assert "lottieData" not in body
    assert "lottiePromise" not in body


# ---------------------------------------------------------------------------
# 3. 容错降级链路保留
# ---------------------------------------------------------------------------


def test_preload_resources_keeps_safe_read_text_file_fallback() -> None:
    """须保留 ``safeReadTextFile`` fallback（workspace trust 失败时）。"""
    body = _extract_preload_resources_body(_read(WEBVIEW_TS))
    safe_calls = re.findall(r"safeReadTextFile\s*\(", body)
    # locale helper 与 svg 各一次 safeReadTextFile
    assert len(safe_calls) >= 2, (
        f"_preloadResources 应当至少 2 次调用 ``safeReadTextFile(...)`` 兜底；"
        f"当前 {len(safe_calls)} 次，可能漏写了 fallback 链路"
    )


def test_preload_resources_keeps_vscode_fs_read_file_main_path() -> None:
    """``_preloadResources`` 函数体仍应保留 ``vscode.workspace.fs.readFile`` 主路径。

    主路径是 VS Code 推荐写法（走 workspace trust 检查 + 跨 remote
    workspace 兼容），fallback 才用 ``fs.readFileSync``。两者都不能丢。
    """
    body = _extract_preload_resources_body(_read(WEBVIEW_TS))
    main_calls = re.findall(r"vscode\.workspace\.fs\.readFile\s*\(", body)
    # locale helper 1 次 + svg 1 次；Lottie JSON 留给 webview 端 lazy fetch。
    assert len(main_calls) >= 2, (
        f"_preloadResources 应当至少 2 次 ``vscode.workspace.fs.readFile`` 主路径；"
        f"当前 {len(main_calls)} 次，可能漏写"
    )


# ---------------------------------------------------------------------------
# 4. cache guard 与签名仍存在
# ---------------------------------------------------------------------------


def test_load_locale_keeps_cache_short_circuit() -> None:
    """``loadLocale`` 入口应当先检查 ``_cachedLocales[loc]`` 命中并 ``return``。

    pre-fix 串行 for-loop 起手用 ``if (this._cachedLocales[loc]) continue``
    避免重复 read。post-fix 改 helper 形态后必须改成 ``return``，否则
    缓存命中也会去走 vscode.workspace.fs.readFile，浪费 ~12 ms。
    """
    body = _extract_preload_resources_body(_read(WEBVIEW_TS))
    locale_match = re.search(
        r"const\s+loadLocale\s*=\s*async\s*\(\s*loc\s*:\s*string\s*\)\s*"
        r":\s*Promise<\s*void\s*>\s*=>\s*\{",
        body,
    )
    assert locale_match
    locale_body = _extract_block_by_brace(body, locale_match.end() - 1)
    assert re.search(
        r"if\s*\(\s*this\._cachedLocales\s*\[\s*loc\s*\]\s*\)\s*return",
        locale_body,
    ), (
        "``loadLocale`` 应当起手 ``if (this._cachedLocales[loc]) return`` "
        "短路；缺它则二次 ``resolveWebviewView`` 也会重读 disk"
    )


def test_load_static_assets_keeps_cache_short_circuit() -> None:
    """``loadStaticAssets`` 入口应当先检查 ``_cachedStaticAssets`` 命中并 ``return``。

    同样的二次命中短路，缺它则二次 ``resolveWebviewView`` 也会重读 svg。
    """
    text = _read(WEBVIEW_TS)
    body = _extract_preload_resources_body(text)
    static_match = re.search(
        r"const\s+loadStaticAssets\s*=\s*async\s*\(\s*\)\s*"
        r":\s*Promise<\s*void\s*>\s*=>\s*\{",
        body,
    )
    assert static_match
    static_body = _extract_block_by_brace(body, static_match.end() - 1)
    assert re.search(
        r"if\s*\(\s*this\._cachedStaticAssets\s*\)\s*return",
        static_body,
    ), (
        "``loadStaticAssets`` 应当起手 ``if (this._cachedStaticAssets) return`` "
        "短路；缺它则缓存命中也会重读 svg"
    )


def test_load_static_assets_writes_back_cached_object_at_end() -> None:
    """``loadStaticAssets`` 只缓存 ``activityIconSvg``。"""
    text = _read(WEBVIEW_TS)
    body = _extract_preload_resources_body(text)
    static_match = re.search(
        r"const\s+loadStaticAssets\s*=\s*async\s*\(\s*\)\s*"
        r":\s*Promise<\s*void\s*>\s*=>\s*\{",
        body,
    )
    assert static_match
    static_body = _extract_block_by_brace(body, static_match.end() - 1)
    assign_match = re.search(
        r"this\._cachedStaticAssets\s*=\s*\{\s*activityIconSvg\s*:\s*svgText\s*\}",
        static_body,
    )
    assert assign_match, (
        "loadStaticAssets 应写 ``this._cachedStaticAssets = { activityIconSvg: svgText }``，"
        "且不应再包含 lottieData"
    )
    assert "lottieData" not in static_body


# 并行读与唯一性


def test_preload_resources_parallelizes_critical_reads() -> None:
    """须保持 ``Promise.all`` 并行 critical reads。"""
    body = _extract_preload_resources_body(_read(WEBVIEW_TS))
    assert "Promise.all" in body, (
        "_preloadResources 的 critical reads 必须保持 Promise.all 并行"
    )


def test_preload_resources_singly_defined() -> None:
    """``_preloadResources`` 必须只定义一次。

    防御 refactor 误把新版本附加在旧版本之后但漏删旧版本，导致 hot path
    走了哪一份不可控（TS 编译器允许同名 method 重复但 runtime 取最后一个）。
    """
    text = _read(WEBVIEW_TS)
    matches = re.findall(
        r"private\s+async\s+_preloadResources\s*\(\s*\)\s*:\s*Promise<\s*void\s*>",
        text,
    )
    assert len(matches) == 1, (
        f"_preloadResources 应当只定义一次，当前 {len(matches)} 次；"
        f" 重复定义会让 hot path 走最后一份，旧版本变 dead code 但仍占 bundle 体积"
    )


# ---------------------------------------------------------------------------
# 6. 调用点（``resolveWebviewView``）保持 ``await``
# ---------------------------------------------------------------------------


def test_resolve_webview_view_still_awaits_preload_resources() -> None:
    """``resolveWebviewView`` 仍须 ``await this._preloadResources()`` 后再渲染。"""
    text = _read(WEBVIEW_TS)
    resolve_match = re.search(
        r"async\s+resolveWebviewView\s*\([\s\S]*?\)\s*:\s*Promise<\s*void\s*>\s*\{",
        text,
    )
    assert resolve_match, "webview.ts 找不到 resolveWebviewView 方法"
    resolve_body = _extract_block_by_brace(text, resolve_match.end() - 1)
    assert re.search(
        r"await\s+Promise\.all\s*\(\s*\[[\s\S]*?this\._preloadResources\s*\(\s*\)",
        resolve_body,
    ), (
        "resolveWebviewView 仍应 await 包含 ``this._preloadResources()`` 的 Promise.all；"
        " 改成 fire-and-forget 会让 webview 拿空 locale 渲染，破坏 i18n 合约"
    )
