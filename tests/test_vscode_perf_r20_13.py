"""源码级锁：VS Code 扩展激活与 webview 首屏路径的性能相关写法。

覆盖惰性的 ``getBuildId``（``existsSync(.git)`` 先于 ``execSync``）、构造器注入版本号、
并行读 locale、只注册当前语言和 ``en`` 的 i18n 注册、缓存 inline locales JSON，
以及状态栏轮询不重复刷新（见各 ``test_*``）。
"""

from __future__ import annotations

import re
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
VSCODE_DIR = REPO_ROOT / "packages" / "vscode"
EXTENSION_TS = VSCODE_DIR / "extension.ts"
WEBVIEW_TS = VSCODE_DIR / "webview.ts"
WEBVIEW_UI_JS = VSCODE_DIR / "webview-ui.js"


def _read(path: Path) -> str:
    assert path.exists(), f"目标文件缺失：{path}"
    return path.read_text(encoding="utf-8")


def _extract_block_by_brace(text: str, start_idx: int) -> str:
    """从 ``start_idx`` 处的 ``{`` 起做 brace-balance 扫描，返回完整 block 字符串。"""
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


def _extract_function_body_after(text: str, name_pattern: str) -> str:
    """匹配 ``name_pattern``（regex），从其结尾开始扫描下一个 ``{``，返回 body。"""
    m = re.search(name_pattern, text)
    assert m, f"未找到模式：{name_pattern!r}"
    cursor = m.end()
    while cursor < len(text) and text[cursor] != "{":
        cursor += 1
    assert cursor < len(text), f"模式 {name_pattern!r} 之后找不到 '{{'"
    return _extract_block_by_brace(text, cursor)


# ---------------------------------------------------------------------------
# A. ``getBuildId`` 惰性计算，先用 ``fs.existsSync(.git)`` 守卫
# ---------------------------------------------------------------------------


def test_a_get_build_id_function_exists() -> None:
    """``extension.ts`` 必须包含 ``function getBuildId()``，不能是顶层 IIFE。

    顶层 IIFE ``const BUILD_ID = (() => {...})()`` 在模块加载时就执行
    ``execSync('git rev-parse')``。惰性函数在 ``activate`` 调用它时，才决定要不要
    fork 子进程。
    """
    text = _read(EXTENSION_TS)
    assert re.search(r"function\s+getBuildId\s*\(\s*\)", text), (
        "extension.ts 应定义 ``function getBuildId()`` 惰性计算器；"
        "顶层 IIFE ``const BUILD_ID = (() => {...})()`` 会在模块加载时就跑"
        " ``execSync('git rev-parse')``，生产 VSIX 也要为此 fork 一次。"
    )


def test_a_no_top_level_build_id_iife() -> None:
    """``extension.ts`` 顶层不得有 ``const BUILD_ID = (() => {...})()`` IIFE。

    惰性函数与 IIFE 并存时，IIFE 的开销照旧，还多出一份要维护的代码。
    """
    text = _read(EXTENSION_TS)
    assert not re.search(
        r"const\s+BUILD_ID\s*:\s*string\s*=\s*\(\s*\(\s*\)\s*=>\s*\{",
        text,
    ), (
        "extension.ts 顶层不应有 ``const BUILD_ID = (() => {...})()`` IIFE；"
        "它在模块加载时就跑 execSync。"
    )


def test_a_get_build_id_uses_fs_existsSync_for_git_dir() -> None:
    """``getBuildId`` 函数体必须先 ``fs.existsSync(.../.git)`` 才 ``execSync``。

    生产 VSIX 里没有 ``.git``：``existsSync`` 为假时直接返回 ``'dev'``，省掉一次 fork + exec。
    """
    text = _read(EXTENSION_TS)
    body = _extract_function_body_after(text, r"function\s+getBuildId\s*\(\s*\)")
    assert re.search(r"fs\.existsSync\s*\([^)]*\.git", body), (
        "getBuildId 必须有 ``fs.existsSync(... '.git' ...)`` 守卫；"
        "没有它，生产 VSIX 也会 fork 一次 git。"
    )


def test_a_get_build_id_existsSync_precedes_execSync() -> None:
    """``getBuildId`` 中 ``fs.existsSync`` 必须出现在 ``execSync`` 之前。"""
    text = _read(EXTENSION_TS)
    body = _extract_function_body_after(text, r"function\s+getBuildId\s*\(\s*\)")
    exists_match = re.search(r"fs\.existsSync\s*\(", body)
    exec_match = re.search(r"execSync\s*\(", body)
    assert exists_match, "getBuildId 缺 fs.existsSync 调用"
    assert exec_match, "getBuildId 缺 execSync 调用"
    assert exists_match.start() < exec_match.start(), (
        "fs.existsSync 必须在 execSync 之前，否则守卫不起作用。"
    )


def test_a_get_build_id_caches_result() -> None:
    """``getBuildId`` 多次调用返回缓存值，不重复跑 existsSync / execSync。

    模块级 ``_cachedBuildId`` 保存结果：第一次调用计算，之后直接返回。
    """
    text = _read(EXTENSION_TS)
    assert re.search(r"_cachedBuildId\s*:\s*string\s*\|\s*null\s*=\s*null", text), (
        "extension.ts 应声明 ``let _cachedBuildId: string | null = null`` 缓存槽位；"
        "没有它，getBuildId 每次调用都要重跑 existsSync。"
    )
    body = _extract_function_body_after(text, r"function\s+getBuildId\s*\(\s*\)")
    assert re.search(r"_cachedBuildId\s*!==\s*null", body), (
        "getBuildId 函数体应包含 ``if (_cachedBuildId !== null) return _cachedBuildId``"
        " 缓存命中分支。"
    )


def test_a_activate_uses_get_build_id_call() -> None:
    """``activate`` 中应调用 ``getBuildId()`` 而不是直接引用顶层 ``BUILD_ID`` 常量。"""
    text = _read(EXTENSION_TS)
    assert re.search(r"buildId:\s*getBuildId\s*\(\s*\)", text), (
        "activate 应通过 ``getBuildId()`` 取值；直接引用 ``BUILD_ID`` 常量，"
        "就还需要顶层 IIFE。"
    )


# ---------------------------------------------------------------------------
# B+F. ``webview.ts::WebviewProvider`` 接 ``extensionVersion`` 构造器参数
# ---------------------------------------------------------------------------


def test_b_constructor_accepts_extension_version_param() -> None:
    """``WebviewProvider`` 构造器签名必须显式接受 ``extensionVersion`` 参数。"""
    text = _read(WEBVIEW_TS)
    constructor_match = re.search(
        r"constructor\s*\([\s\S]*?\)\s*\{",
        text,
    )
    assert constructor_match, "webview.ts 找不到 WebviewProvider constructor"
    sig = constructor_match.group(0)
    assert re.search(r"extensionVersion\s*:\s*string", sig), (
        "WebviewProvider 构造器应声明 ``extensionVersion: string`` 参数；"
        "没有它，宿主端没法把版本号传给 WebviewProvider。"
    )


def test_b_extension_version_field_declared() -> None:
    """``WebviewProvider`` 应有 ``private _extensionVersion: string`` 字段。"""
    text = _read(WEBVIEW_TS)
    assert re.search(r"private\s+_extensionVersion\s*:\s*string", text), (
        "WebviewProvider 应声明 ``private _extensionVersion: string`` 实例字段；"
        "没有它，_getHtmlContent 用不上构造器传入的版本号。"
    )


def test_b_constructor_assigns_extension_version() -> None:
    """构造器必须把入参 ``extensionVersion`` 赋给 ``this._extensionVersion``。"""
    text = _read(WEBVIEW_TS)
    assert re.search(
        r"this\._extensionVersion\s*=\s*[\s\S]*?extensionVersion",
        text,
    ), "构造器必须做 ``this._extensionVersion = ...`` 赋值（值来自参数）"


def test_f_get_html_content_does_not_call_get_extension() -> None:
    """``_getHtmlContent`` 不得调用 ``vscode.extensions.getExtension(...)``（版本由构造器注入）。"""
    text = _read(WEBVIEW_TS)
    body = _extract_function_body_after(
        text, r"_getHtmlContent\s*\(\s*webview:\s*vscode\.Webview\s*\)\s*:\s*string"
    )
    assert not re.search(r"vscode\.extensions\.getExtension\s*\(", body), (
        "_getHtmlContent 函数体不应调用 ``vscode.extensions.getExtension(...)``；"
        "版本号用 ``this._extensionVersion``（构造器传入）。"
    )


def test_f_get_html_content_uses_cached_extension_version() -> None:
    """``_getHtmlContent`` 应使用 ``this._extensionVersion`` 取版本号。"""
    text = _read(WEBVIEW_TS)
    body = _extract_function_body_after(
        text, r"_getHtmlContent\s*\(\s*webview:\s*vscode\.Webview\s*\)\s*:\s*string"
    )
    assert re.search(r"this\._extensionVersion", body), (
        "_getHtmlContent 应使用 ``this._extensionVersion`` 取版本号，"
        "不要每次渲染都向 VS Code 查扩展信息。"
    )


def test_f_extension_ts_passes_version_to_provider() -> None:
    """``extension.ts`` 调 ``new WebviewProvider`` 时必须把 ``EXT_VERSION`` 传进去。"""
    text = _read(EXTENSION_TS)
    new_match = re.search(r"new\s+WebviewProvider\s*\(", text)
    assert new_match, "extension.ts 找不到 ``new WebviewProvider(`` 调用"
    paren_start = new_match.end() - 1
    depth = 0
    end_idx = -1
    for idx in range(paren_start, len(text)):
        ch = text[idx]
        if ch == "(":
            depth += 1
        elif ch == ")":
            depth -= 1
            if depth == 0:
                end_idx = idx
                break
    assert end_idx > 0, "无法平衡 ``new WebviewProvider(...)`` 括号"
    args_text = text[paren_start + 1 : end_idx]
    assert re.search(r"\bEXT_VERSION\b", args_text), (
        "extension.ts ``new WebviewProvider(...)`` 调用必须把 EXT_VERSION 传进去；"
        "没有它，webview 不知道版本号，settings 页面 footer 会显示 0.0.0。"
    )


# ---------------------------------------------------------------------------
# C. ``activate`` 是 async，locale 并行加载
# ---------------------------------------------------------------------------


def test_c_activate_is_async() -> None:
    """``activate`` 必须签名为 ``async function activate(...): Promise<void>``。"""
    text = _read(EXTENSION_TS)
    assert re.search(
        r"async\s+function\s+activate\s*\([^)]*\)\s*:\s*Promise<\s*void\s*>", text
    ), (
        "extension.ts ``activate`` 应为 ``async function activate(context):"
        " Promise<void>``，以便 locale 并行 readFile。"
    )


def test_c_locale_loading_uses_promises_read_file_and_parallel() -> None:
    """``activate`` 内 locale 加载用 ``fs.promises.readFile`` + ``Promise.all`` 并行。

    串行的 ``for`` 加 ``fs.readFileSync`` 让几次读文件排队；promise 收集器加
    ``Promise.all`` 让它们同时进行。
    """
    text = _read(EXTENSION_TS)
    body_start = re.search(
        r"function\s+activate\s*\([^)]*\)[^{]*\{", text
    ) or re.search(r"async\s+function\s+activate\s*\([^)]*\)[^{]*\{", text)
    assert body_start
    activate_body = _extract_block_by_brace(text, body_start.end() - 1)
    assert "const localeReads: Promise<void>[] = []" in activate_body
    assert 'for (const loc of ["en", "zh-CN", "zh-TW"])' in activate_body
    assert (
        "localeReads.push(loadHostLocale(localesDir, loc, hostLocales))"
        in activate_body
    )
    assert "await Promise.all(localeReads)" in activate_body, (
        "activate 应用 promise 收集器加 ``Promise.all`` 并行加载 locale；"
        "串行的 ``fs.readFileSync`` 会让读文件排队。"
    )
    # ``fs.promises.readFile`` 的调用在 ``loadHostLocale`` 里
    loader = re.search(r"function\s+loadHostLocale\s*\([^)]*\)[^{]*\{", text)
    assert loader, "loadHostLocale 帮手函数必须存在"
    loader_body = _extract_block_by_brace(text, loader.end() - 1)
    assert "fs.promises.readFile" in loader_body, (
        "loadHostLocale 应使用 ``fs.promises.readFile``；"
        "``fs.readFileSync`` 会阻塞激活。"
    )


def test_c_activate_no_top_level_fs_readFileSync_for_locales() -> None:
    """``activate`` 函数体不得用 ``fs.readFileSync`` 读 locale。"""
    text = _read(EXTENSION_TS)
    body_start = re.search(r"async\s+function\s+activate\s*\([^)]*\)[^{]*\{", text)
    assert body_start, "activate 必须是 async function"
    body = _extract_block_by_brace(text, body_start.end() - 1)
    # 其它地方可以用 fs.readFileSync；这里只查读 locale 的两种写法
    # （和 ``localesDir`` 或 ``loc + '.json'`` 相邻）。
    locale_sync_patterns = [
        r"fs\.readFileSync\s*\([^)]*localesDir",
        r"fs\.readFileSync\s*\([^)]*loc\s*\+\s*['\"]\.json['\"]",
    ]
    for pat in locale_sync_patterns:
        assert not re.search(pat, body), (
            f"activate 不应用 ``fs.readFileSync`` 同步加载 locale（pattern: {pat}）；"
            "请用 ``fs.promises.readFile`` 加 ``Promise.all``。"
        )


# ---------------------------------------------------------------------------
# D. ``webview-ui.js::ensureI18nReady`` 只注册当前语言和 'en'
# ---------------------------------------------------------------------------


def test_d_ensure_i18n_ready_only_eager_registers_active_plus_en() -> None:
    """``ensureI18nReady`` IIFE 只注册当前语言和 ``en``，不用 ``Object.keys(allLocales)`` 全量循环。

    全量循环会在启动时对每种 locale 调一次 ``i18n.registerLocale``。
    """
    text = _read(WEBVIEW_UI_JS)
    iife_match = re.search(
        r";\(function\s+ensureI18nReady\s*\(\s*\)\s*\{",
        text,
    )
    assert iife_match, "webview-ui.js 找不到 ensureI18nReady IIFE"
    iife_body = _extract_block_by_brace(text, iife_match.end() - 1)
    assert "Object.keys(allLocales)" not in iife_body, (
        "ensureI18nReady IIFE 不应用 ``Object.keys(allLocales)`` 全量注册；"
        "只注册当前语言与 'en'。"
    )


def test_d_ensure_i18n_ready_registers_active_and_en_fallback() -> None:
    """IIFE 必须有「register active 语言」+「register 'en' fallback」两条路径。"""
    text = _read(WEBVIEW_UI_JS)
    iife_match = re.search(
        r";\(function\s+ensureI18nReady\s*\(\s*\)\s*\{",
        text,
    )
    assert iife_match
    iife_body = _extract_block_by_brace(text, iife_match.end() - 1)
    # IIFE 要同时处理当前语言（activeLang）和 en 兜底
    assert "activeLang" in iife_body, (
        "IIFE 应使用 ``activeLang`` 变量名表达 active 语言（语义清晰）"
    )
    assert re.search(r"activeLang\s*!==\s*['\"]en['\"]", iife_body), (
        "IIFE 应当有 ``activeLang !== 'en'`` 分支判断 'en' fallback 是否需要额外 register"
    )


def test_d_ensure_locale_registered_helper_exists() -> None:
    """须定义 ``ensureLocaleRegistered``，供 ``applyServerLanguage`` 在切换语言时补注册 locale。"""
    text = _read(WEBVIEW_UI_JS)
    assert re.search(r"function\s+ensureLocaleRegistered\s*\(", text), (
        "webview-ui.js 应定义 ``function ensureLocaleRegistered(targetLang)`` helper；"
        "缺它则切换语言时无法补注册 locale。"
    )


def test_d_apply_server_language_calls_ensure_locale_registered() -> None:
    """``applyServerLanguage`` 必须在 ``setLang`` 之前调 ``ensureLocaleRegistered``。"""
    text = _read(WEBVIEW_UI_JS)
    func_match = re.search(
        r"function\s+applyServerLanguage\s*\(\s*lang\s*\)\s*\{", text
    )
    assert func_match, "webview-ui.js 找不到 applyServerLanguage 函数"
    body = _extract_block_by_brace(text, func_match.end() - 1)
    ensure_match = re.search(r"ensureLocaleRegistered\s*\(", body)
    setlang_match = re.search(r"i18n\.setLang\s*\(", body)
    assert ensure_match, (
        "applyServerLanguage 应在切语言前调 ``ensureLocaleRegistered(normalized)``"
        " 补注册"
    )
    assert setlang_match, "applyServerLanguage 应当含 ``i18n.setLang(...)``"
    assert ensure_match.start() < setlang_match.start(), (
        "ensureLocaleRegistered 必须在 i18n.setLang 之前；"
        "setLang 之后才补注册的话，切语言的瞬间 ``t()`` 仍回落到英文（竞态）。"
    )


# ---------------------------------------------------------------------------
# E. ``webview.ts::_getHtmlContent`` 缓存 inline allLocales JSON
# ---------------------------------------------------------------------------


def test_e_inline_all_locales_cache_fields_declared() -> None:
    """``WebviewProvider`` 应有 ``_cachedInlineAllLocalesJson`` + ``_cachedInlineAllLocalesKey`` 字段。"""
    text = _read(WEBVIEW_TS)
    assert re.search(
        r"private\s+_cachedInlineAllLocalesJson\s*:\s*string\s*\|\s*null", text
    ), "缺 ``_cachedInlineAllLocalesJson: string | null`` 字段"
    assert re.search(
        r"private\s+_cachedInlineAllLocalesKey\s*:\s*string\s*\|\s*null", text
    ), (
        "缺 ``_cachedInlineAllLocalesKey: string | null`` 字段（缓存键，"
        " 用于 _cachedLocales 内容变更时让缓存失效）"
    )


def test_e_constructor_initializes_inline_cache_to_null() -> None:
    """构造器必须把 ``_cachedInlineAllLocalesJson`` / ``_cachedInlineAllLocalesKey`` 初始化为 null。"""
    text = _read(WEBVIEW_TS)
    assert re.search(r"this\._cachedInlineAllLocalesJson\s*=\s*null", text), (
        "构造器应初始化 ``this._cachedInlineAllLocalesJson = null``"
    )
    assert re.search(r"this\._cachedInlineAllLocalesKey\s*=\s*null", text), (
        "构造器应初始化 ``this._cachedInlineAllLocalesKey = null``"
    )


def test_e_get_html_content_uses_cached_inline_all_locales() -> None:
    """``_getHtmlContent`` 应当先查 ``_cachedInlineAllLocalesJson`` 缓存命中。"""
    text = _read(WEBVIEW_TS)
    body = _extract_function_body_after(
        text, r"_getHtmlContent\s*\(\s*webview:\s*vscode\.Webview\s*\)\s*:\s*string"
    )
    assert "_cachedInlineAllLocalesJson" in body, (
        "_getHtmlContent 应当查 ``this._cachedInlineAllLocalesJson`` 缓存。"
    )
    assert "_cachedInlineAllLocalesKey" in body, (
        "_getHtmlContent 应当用 ``this._cachedInlineAllLocalesKey`` 比对签名（locale 名 + key 计数）"
    )


def test_e_inline_all_locales_signature_uses_locale_names_and_key_counts() -> None:
    """缓存键必须同时含 locale 名和各 locale 字典的 key 数。

    键只含 locale 名（如 ``'en|zh-CN'``）时，``_cachedLocales`` 的内容换了
    （例如热重载注入了新条目），缓存不会失效，HTML 会带着过期的 JSON。
    """
    text = _read(WEBVIEW_TS)
    body = _extract_function_body_after(
        text, r"_getHtmlContent\s*\(\s*webview:\s*vscode\.Webview\s*\)\s*:\s*string"
    )
    # 签名里每一项是 ``${name}:${Object.keys(allLocales[name] ...).length}``
    assert re.search(
        r"\$\{name\}\s*:\s*\$\{\s*Object\.keys\s*\(\s*allLocales\s*\[\s*name\s*\]",
        body,
    ), (
        "签名每一项必须是 ``name:Object.keys(allLocales[name]).length``：locale 名加 entry 数"
    )


# ---------------------------------------------------------------------------
# 跨文件的约定
# ---------------------------------------------------------------------------


def test_cumulative_ext_version_pipeline_intact() -> None:
    """``extension.ts → webview.ts`` 版本号传输链路一致。"""
    ext_text = _read(EXTENSION_TS)
    wv_text = _read(WEBVIEW_TS)
    assert re.search(r"let\s+EXT_VERSION\s*=", ext_text), (
        "extension.ts 应保留 ``let EXT_VERSION`` 变量"
    )
    assert re.search(r"new\s+WebviewProvider\s*\([\s\S]*?EXT_VERSION", ext_text), (
        "new WebviewProvider 调用必须包含 EXT_VERSION 实参"
    )
    constructor_match = re.search(
        r"constructor\s*\([\s\S]*?\)\s*\{",
        wv_text,
    )
    assert constructor_match
    sig = constructor_match.group(0)
    assert re.search(r"extensionVersion\s*:\s*string", sig), (
        "WebviewProvider constructor 的形参列表必须显式声明 ``extensionVersion: string``"
    )


def test_status_bar_poll_changed_path_does_not_apply_twice() -> None:
    """状态变化的轮询路径不应重复写 status bar。

    ``changed`` 分支已经调用一次 ``applyStatusBarPresentation``；
    ``statusBarShown`` 的保底刷新只在没有变化时执行。否则同一次 ``/api/tasks``
    成功响应会重复写 text / tooltip / accessibilityInformation。
    """
    text = _read(EXTENSION_TS)
    body = _extract_function_body_after(
        text, r"const\s+updateStatusBar\s*=\s*async\s*\(\s*\)\s*:\s*Promise<[^>]+>"
    )
    assert re.search(
        r"if\s*\(\s*changed\s*\)[\s\S]*?applyStatusBarPresentation", body
    ), "changed 分支应立即刷新 status bar"
    assert "if (!changed && statusBarShown)" in body, (
        "非变化路径才需要用 statusBarShown 做保底刷新；"
        " changed=true 时不能重复调用 applyStatusBarPresentation"
    )
    assert "if (statusBarShown) {\n        applyStatusBarPresentation" not in body
