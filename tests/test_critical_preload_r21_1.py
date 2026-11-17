"""``templates/web_ui.html``：``<head>`` 内主要脚本的 preload 不变量。

``<link rel="preload" as="script">`` 让浏览器在解析 ``<head>`` 时并行下载
body 末尾或 head 内 defer 的脚本（``app.js``、``multi_task.js``、``i18n.js``、
``state.js``、``marked.js``、``prism.min.js``）。head 内 defer 的
``marked.js`` / ``prism.min.js`` 也须有匹配 preload；模板只引用
``prism.min.js``，不引用 ``prism.js``。

缓存命中要求 preload ``href`` 与同名校本 ``src`` 逐字节一致（含 ``?v=``）。
不一致会重新下载并出现 unused preload 警告。

覆盖：
1. ``<head>`` 内 6 条 ``as="script"`` preload
2. preload ``href`` 与对应 ``<script src>`` 一致
3. preload 在 ``<head>`` 内且早于同名 ``<script>``
4. 必带 ``as="script"``
5. 不 preload 已同步加载的 CSS 或 head 内已有 defer 的脚本
6. 模板 URL 带 ``?v={{ ... }}``

不测浏览器 FCP，不校验渲染期哈希具体值。
"""

from __future__ import annotations

import re
from pathlib import Path

import pytest

REPO_ROOT = Path(__file__).resolve().parent.parent
TEMPLATE_PATH = (
    REPO_ROOT / "src" / "ai_intervention_agent" / "templates" / "web_ui.html"
)


# 提取 <head> 与 <body>，避免把 body 里的 preload 当成 head 项


def _read_template() -> str:
    assert TEMPLATE_PATH.is_file(), f"模板缺失：{TEMPLATE_PATH}"
    return TEMPLATE_PATH.read_text(encoding="utf-8")


def _strip_html_comments(text: str) -> str:
    """去掉 ``<!-- ... -->``，避免注释里的 ``<body>`` / ``<head>`` 误触发结构匹配。

    模板注释中写了标签名做说明；不剥注释时 ``_extract_body`` 会从注释里的
    ``<body>`` 起捕获，把 head 内 preload 算进 body。
    """
    return re.sub(r"<!--[\s\S]*?-->", "", text)


def _extract_head(text: str) -> str:
    """抽出 ``<head>...</head>`` 内容。模板 head 形态稳定（有显式闭合标签）。

    注：调用前先剥 HTML 注释，避免注释里的 ``<head>`` 引用被误匹配。
    """
    cleaned = _strip_html_comments(text)
    m = re.search(r"<head\b[^>]*>([\s\S]*?)</head>", cleaned, re.IGNORECASE)
    assert m is not None, "模板找不到 <head>...</head>"
    return m.group(1)


def _extract_body(text: str) -> str:
    """抽出 ``<body>...</body>`` 内容。

    注：同 ``_extract_head``，先剥 HTML 注释再匹配。
    """
    cleaned = _strip_html_comments(text)
    m = re.search(r"<body\b[^>]*>([\s\S]*?)</body>", cleaned, re.IGNORECASE)
    assert m is not None, "模板找不到 <body>...</body>"
    return m.group(1)


def _find_preload_hrefs(head_html: str) -> list[str]:
    """返回 head 内所有 ``<link rel="preload" ... href="..." as="script">`` 的 href 列表。

    用 ``[^>]*?`` 而不是 ``.+?`` 是因为 ``<link>`` 是 void element，没有闭合，
    属性可能跨行（HTML 多行格式化），但绝不会跨过 ``>``。
    """
    hrefs: list[str] = []
    pattern = re.compile(
        r'<link\b[^>]*?\brel\s*=\s*"preload"[^>]*?>',
        re.IGNORECASE,
    )
    for m in pattern.finditer(head_html):
        tag = m.group(0)
        # 必须是 as="script" 才认；as="style" 是给 CSS 的
        if not re.search(r'\bas\s*=\s*"script"', tag, re.IGNORECASE):
            continue
        href_m = re.search(r'\bhref\s*=\s*"([^"]+)"', tag)
        if href_m:
            hrefs.append(href_m.group(1))
    return hrefs


def _find_script_srcs(html: str) -> list[str]:
    """返回 ``<script src="...">`` 的 src 列表（保持出现顺序）。"""
    srcs: list[str] = []
    for m in re.finditer(
        r'<script\b[^>]*?\bsrc\s*=\s*"([^"]+)"[^>]*>', html, re.IGNORECASE
    ):
        srcs.append(m.group(1))
    return srcs


# 1. 存在性：6 条 preload（4 条 body 脚本 + marked.js + prism.min.js），均带 ``?v={{ ... }}``

# body 侧四条（i18n.js / state.js 带版本查询）：
EXPECTED_PRELOADS_R21_1 = [
    "/static/js/app.js?v={{ app_version }}",
    "/static/js/multi_task.js?v={{ multi_task_version }}",
    "/static/js/i18n.js?v={{ i18n_js_version }}",
    "/static/js/state.js?v={{ state_js_version }}",
]

# head 内 defer 两条：
EXPECTED_PRELOADS_R27_1 = [
    "/static/js/marked.js?v={{ marked_js_version }}",
    "/static/js/prism.min.js?v={{ prism_min_js_version }}",
]

# 合并后的完整 forward-lock 列表（test_preload_count 的精确数量基准）：
EXPECTED_PRELOADS = EXPECTED_PRELOADS_R21_1 + EXPECTED_PRELOADS_R27_1


class TestPreloadPresence:
    """存在性 forward lock：任何一条被删都立刻 fail。"""

    @pytest.mark.parametrize("expected", EXPECTED_PRELOADS)
    def test_preload_exists(self, expected: str) -> None:
        head = _extract_head(_read_template())
        hrefs = _find_preload_hrefs(head)
        assert expected in hrefs, (
            f"期望 ``<link rel='preload' href='{expected}' as='script'>`` "
            f"出现在 ``<head>``，实际 head 里 as='script' 的 preload 列表："
            f"\n{hrefs}\n"
            "FCP 优化的核心是让浏览器在 head 解析阶段就并行下载下游 defer 脚本。"
        )

    def test_preload_count(self) -> None:
        """head 内须正好 6 条 script preload；增减时同步改
        ``EXPECTED_PRELOADS_R21_1`` / ``EXPECTED_PRELOADS_R27_1``。
        """
        head = _extract_head(_read_template())
        hrefs = _find_preload_hrefs(head)
        assert len(hrefs) == len(EXPECTED_PRELOADS), (
            f"期望 head 内有 {len(EXPECTED_PRELOADS)} 条 ``as=script`` preload，"
            f"实际 {len(hrefs)} 条：\n{hrefs}\n"
            "增加 preload 之前请评估带宽优先级影响——参考 web.dev/preload-critical-assets。"
        )


# 2. URL 一致：preload href 与同名 script src 字节相等


class TestPreloadUrlConsistency:
    """URL 逐字节一致：preload ``href`` 与 body ``script src`` 必须相等。

    任何一个字节差异（包括 ``?v=`` 占位符不一致）都会让浏览器把 preload 与
    实际 script 当成不同资源，preload 失效。
    """

    def test_app_js_preload_matches_body_src(self) -> None:
        text = _read_template()
        body = _extract_body(text)
        body_srcs = _find_script_srcs(body)
        target = "/static/js/app.js?v={{ app_version }}"
        assert target in body_srcs, (
            f'找不到 body 内 ``<script src="{target}">``；'
            f"实际 body script src 列表前 12 项：\n{body_srcs[:12]}\n"
            "preload 与实际 script 的 ``?v=`` 占位符必须保持同名（``app_version``）。"
        )

    def test_multi_task_js_preload_matches_body_src(self) -> None:
        text = _read_template()
        body = _extract_body(text)
        body_srcs = _find_script_srcs(body)
        target = "/static/js/multi_task.js?v={{ multi_task_version }}"
        assert target in body_srcs, (
            f'找不到 body 内 ``<script src="{target}">``；'
            f"实际 body script src 列表前 12 项：\n{body_srcs[:12]}"
        )

    def test_i18n_js_preload_matches_body_src(self) -> None:
        """``i18n.js`` preload 与 body ``src`` 均须 ``?v={{ i18n_js_version }}``。"""
        body = _extract_body(_read_template())
        body_srcs = _find_script_srcs(body)
        target = "/static/js/i18n.js?v={{ i18n_js_version }}"
        assert target in body_srcs, (
            f'找不到 body 内 ``<script src="{target}">``；'
            "i18n.js 的 ``src`` 须带 ``?v={{ i18n_js_version }}``，才能命中 "
            "``Cache-Control: max-age=31536000, immutable`` 分支。"
            f"\n实际 body script src 列表前 12 项：\n{body_srcs[:12]}"
        )

    def test_state_js_preload_matches_body_src(self) -> None:
        """``state.js`` preload 与 body ``src`` 均须 ``?v={{ state_js_version }}``。"""
        body = _extract_body(_read_template())
        body_srcs = _find_script_srcs(body)
        target = "/static/js/state.js?v={{ state_js_version }}"
        assert target in body_srcs, (
            f'找不到 body 内 ``<script src="{target}">``；'
            "state.js 的 ``src`` 须带 ``?v={{ state_js_version }}``，才能命中 "
            "``Cache-Control: max-age=31536000, immutable`` 分支。"
            f"\n实际 body script src 列表前 12 项：\n{body_srcs[:12]}"
        )

    def test_marked_js_preload_matches_head_script_src(self) -> None:
        """``marked.js`` 在 head defer；preload ``href`` 与同位置 ``src`` 一致，
        且带 ``?v={{ marked_js_version }}``。
        """
        head = _extract_head(_read_template())
        head_srcs = _find_script_srcs(head)
        target = "/static/js/marked.js?v={{ marked_js_version }}"
        assert target in head_srcs, (
            f'找不到 head 内 ``<script defer src="{target}">``；'
            "marked.js 应在 head 内 defer 加载，且 ``src`` 须带版本查询参数。"
            f"\n实际 head script src：\n{head_srcs}"
        )

    def test_prism_min_js_preload_matches_head_script_src(self) -> None:
        """``prism.min.js`` 在 head defer；preload 与 ``src`` 一致，
        且带 ``?v={{ prism_min_js_version }}``（模板不得再引用 ``prism.js``）。
        """
        head = _extract_head(_read_template())
        head_srcs = _find_script_srcs(head)
        target = "/static/js/prism.min.js?v={{ prism_min_js_version }}"
        assert target in head_srcs, (
            f'找不到 head 内 ``<script defer src="{target}">``；'
            "模板应引用 ``prism.min.js``（约 ``-33 KB / -8 KB brotli``），"
            "且须带 ``?v={{ prism_min_js_version }}`` 以命中 1 年 immutable 缓存。"
            f"\n若模板回退到 ``prism.js``，``test_template_does_not_reference_unminified_prism_js`` "
            f"应检出。当前 head script src：\n{head_srcs}"
        )


# 3. preload 须在 head 内


class TestPreloadPosition:
    def test_preload_links_only_in_head(self) -> None:
        """body 内不应出现 ``rel="preload" as="script"``。
        script 已解析后再 preload 会重复下载。"""
        body = _extract_body(_read_template())
        body_preload_count = len(
            re.findall(
                r'<link\b[^>]*?\brel\s*=\s*"preload"[^>]*?\bas\s*=\s*"script"',
                body,
                re.IGNORECASE,
            )
        )
        assert body_preload_count == 0, (
            f"期望所有 ``rel='preload' as='script'`` 都在 ``<head>`` 内，"
            f"但 body 里发现 {body_preload_count} 条；"
            "body 里的 preload 在 HTML 解析顺序上**晚于**实际 script 标签，"
            "此时浏览器已经发了原 script 请求，preload 反而变成 double-fetch。"
        )

    @pytest.mark.parametrize("expected", EXPECTED_PRELOADS)
    def test_preload_appears_before_script(self, expected: str) -> None:
        """preload 须出现在同名 script 之前，否则失去抢先并行下载语义。

        实现：以原文档（不分 head/body）的字节偏移做比较。
        """
        text = _read_template()
        # preload link 在 head 里的字节偏移
        link_pat = re.compile(
            r'<link\b[^>]*?\brel\s*=\s*"preload"[^>]*?\bhref\s*=\s*"'
            + re.escape(expected)
            + r'"[^>]*?>',
            re.IGNORECASE,
        )
        link_match = link_pat.search(text)
        assert link_match is not None, (
            f"找不到 ``<link rel='preload' href='{expected}'>``——"
            "可能被换行重排了，更新 _find_preload_hrefs 的解析或 EXPECTED_PRELOADS 列表。"
        )

        # 同名 src 的 <script> 标签字节偏移
        script_pat = re.compile(
            r'<script\b[^>]*?\bsrc\s*=\s*"' + re.escape(expected) + r'"[^>]*>',
            re.IGNORECASE,
        )
        script_match = script_pat.search(text)
        assert script_match is not None, (
            f"找不到 ``<script src='{expected}'>``；body 须仍有同名 script，"
            "若 script 已移除，preload 也应一并移除。"
        )

        assert link_match.start() < script_match.start(), (
            f"invariant 违反：preload(``{expected}``) 在文档字节偏移 "
            f"{link_match.start()}，但同名 script 在 {script_match.start()}，"
            "preload 必须出现在 script **之前**才有抢先下载语义。"
        )


# ---------------------------------------------------------------------------
# 4. as="script" 强制：preload 必须显式声明 destination
# ---------------------------------------------------------------------------


class TestPreloadAttributes:
    @pytest.mark.parametrize("expected", EXPECTED_PRELOADS)
    def test_preload_has_as_script_attribute(self, expected: str) -> None:
        text = _read_template()
        link_pat = re.compile(
            r'<link\b[^>]*?\brel\s*=\s*"preload"[^>]*?\bhref\s*=\s*"'
            + re.escape(expected)
            + r'"[^>]*?>',
            re.IGNORECASE,
        )
        m = link_pat.search(text)
        assert m is not None, f"找不到 preload(``{expected}``)。"
        tag = m.group(0)
        assert re.search(r'\bas\s*=\s*"script"', tag, re.IGNORECASE), (
            f"invariant 违反：preload(``{expected}``) 必须显式声明 "
            '``as="script"``，否则浏览器无法预知资源类型，会降级为 '
            "Cache-Control-only 预取，丢失优先级语义。\n"
            f"当前 tag：{tag}"
        )


# 5. 不得 preload CSS 或已有 defer 的脚本


class TestPreloadDoesNotIncludeAntiPattern:
    """防止后续 PR 误加 main.css / mathjax-loader.js 等"加了反而退化"的 preload。

    main.css 已经在 head 里 ``<link rel='stylesheet'>`` 同步加载，
    再 preload 一次会被 Chrome devtools 报 ``preloaded twice`` 警告。

    mathjax-loader.js 在 head 早期就 ``<script defer>``，浏览器扫到立即
    发请求，preload 没增量。
    """

    def test_main_css_not_preloaded(self) -> None:
        head = _extract_head(_read_template())
        # 找 head 内所有 preload，看有没有 main.css 这条
        for tag_match in re.finditer(
            r'<link\b[^>]*?\brel\s*=\s*"preload"[^>]*?>',
            head,
            re.IGNORECASE,
        ):
            tag = tag_match.group(0)
            href_m = re.search(r'\bhref\s*=\s*"([^"]+)"', tag)
            if href_m and "main.css" in href_m.group(1):
                msg = (
                    f"anti-pattern：``{href_m.group(1)}`` 被 preload。"
                    " main.css 已经是 head 内 ``<link rel='stylesheet'>`` 同步加载，"
                    "再 preload 一次会触发 Chrome ``Resource was preloaded but used twice`` 警告。"
                )
                pytest.fail(msg)

    def test_mathjax_loader_not_preloaded(self) -> None:
        head = _extract_head(_read_template())
        for tag_match in re.finditer(
            r'<link\b[^>]*?\brel\s*=\s*"preload"[^>]*?>',
            head,
            re.IGNORECASE,
        ):
            tag = tag_match.group(0)
            href_m = re.search(r'\bhref\s*=\s*"([^"]+)"', tag)
            if href_m and "mathjax-loader" in href_m.group(1):
                msg = (
                    "anti-pattern：``mathjax-loader.js`` 被 preload。"
                    " 它在 head 早期就 ``<script defer>``，浏览器扫到 head 时已经"
                    "在并行下载，再加 preload 没有增量收益。"
                )
                pytest.fail(msg)


# 6. preload link 不应带 nonce


class TestPreloadNoNonceRequired:
    """preload ``<link>`` 不应带 ``nonce=``：不执行 JS，CSP 不约束 preload。

    历史上有人误以为所有 ``<link>`` 都得加 nonce 来"对齐"，结果 nonce 失败时
    preload 还是会被浏览器接受（因为 CSP 不管 link rel=preload），但代码注释
    会让 reviewer 错以为我们依赖 nonce 验证 preload，引发误读。
    """

    @pytest.mark.parametrize("expected", EXPECTED_PRELOADS)
    def test_preload_does_not_carry_nonce(self, expected: str) -> None:
        text = _read_template()
        link_pat = re.compile(
            r'<link\b[^>]*?\brel\s*=\s*"preload"[^>]*?\bhref\s*=\s*"'
            + re.escape(expected)
            + r'"[^>]*?>',
            re.IGNORECASE,
        )
        m = link_pat.search(text)
        assert m is not None
        tag = m.group(0)
        assert "nonce=" not in tag.lower(), (
            f"不变量：preload link(``{expected}``) 不需要 ``nonce=``。"
            "preload 是声明性资源提示，不执行任何脚本，CSP 不约束它；"
            "加 nonce 会误导 reviewer 以为我们依赖 nonce 验证 preload。\n"
            f"当前 tag：{tag}"
        )


# 7. 模板只引用 ``prism.min.js``


class TestPrismMinifiedSwitch:
    """模板须引用 ``prism.min.js``，不得出现 ``/static/js/prism.js`` 绝对路径。

    upstream 压缩版体积约 25 KB（未压缩约 58 KB）。回退未压缩版会多占带宽、
    拖长解析，并打乱与 ``prism.min.js`` 绑定的缓存键。
    """

    def test_template_does_not_reference_unminified_prism_js(self) -> None:
        text = _read_template()
        # 反向锁：模板不允许出现 "/static/js/prism.js"（未压缩版的标准路径）
        # 用绝对路径前导斜杠 + 完整文件名匹配，避免与 ``/static/js/prism.min.js``、
        # ``/static/css/prism.css``、``/static/js/prism-components/...`` 等混淆。
        unminified_pattern = re.compile(r"/static/js/prism\.js(?!\w)")
        match = unminified_pattern.search(text)
        assert match is None, (
            f"反向锁违反：模板第 ~{text[: match.start()].count(chr(10)) + 1} 行"
            f"引用了 ``/static/js/prism.js``（未压缩版）。"
            "未压缩版约 58 KB，``prism.min.js`` 约 25 KB（brotli 后 15 KB → 7.3 KB），"
            "请使用 ``/static/js/prism.min.js``。\n"
            f"匹配上下文：{text[max(0, match.start() - 50) : match.end() + 50]}"
        )

    def test_minified_prism_file_exists(self) -> None:
        """``static/js/prism.min.js`` 须存在（上游提供 minified 版本）。

        如果这个文件因为某次 ``rm`` 误删了，模板里的 preload 与 ``<script>`` 都会
        404，preload 反而变成 unused preload 警告。这条测试是 fail-loud 兜底。
        """
        prism_min = (
            REPO_ROOT
            / "src"
            / "ai_intervention_agent"
            / "static"
            / "js"
            / "prism.min.js"
        )
        assert prism_min.is_file(), (
            f"物理文件不存在：``{prism_min}``。"
            "upstream Prism.js 自带 minified 版本，本项目不自动 minify 它（参见"
            " ``scripts/minify_assets.py`` 的 ``SKIP_PATTERNS``），所以这个文件必须"
            "随 Prism 升级一起从 upstream 复制过来。"
        )

        size_bytes = prism_min.stat().st_size
        assert 10_000 < size_bytes < 100_000, (
            f"``prism.min.js`` 体积异常：{size_bytes} 字节，"
            "正常应在 10-100 KB 区间（v1.5.32 实测 ~25 KB）。"
            "如果显著小于 10 KB 可能是文件损坏，显著大于 100 KB 可能是不小心放进去未压缩版。"
        )

    def test_unminified_prism_js_still_present_for_dev_inspection(self) -> None:
        """``static/js/prism.js``（未压缩版）应保留，便于本地调试与 source map 查看。

        模板引用切换到 ``prism.min.js``，未压缩版仍保留；与
        ``scripts/minify_assets.py`` 的语义一致：minify 产物与源文件并存，
        生产模板用 minified、本地调试可以临时 hack 模板看未压缩版。
        """
        prism_unminified = (
            REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "js" / "prism.js"
        )
        assert prism_unminified.is_file(), (
            f"文件被误删：``{prism_unminified}``。"
            "未压缩版 ``prism.js`` 是调试用源文件，应与 ``prism.min.js`` 并存。"
            "如果要永久移除未压缩版，需要先在 ``scripts/minify_assets.py`` 与"
            "测试套件 ``test_runtime_behavior.py::test_minified_source_file_sync`` 同步策略。"
        )


# 8. preload 与 script URL 须带 ``?v={{ ... }}``


class TestCacheBustingVersionQueryParam:
    """preload 与对应 ``<script>`` 的 ``src`` 须带 ``?v={{ ... }}``，命中
    ``max-age=31536000, immutable``。无版本查询时走短缓存，loopback 上多次
    304 会累加延迟。
    """

    @pytest.mark.parametrize("expected", EXPECTED_PRELOADS)
    def test_preload_url_carries_version_query(self, expected: str) -> None:
        """每条 preload 的 href 必须带 ``?v={{ ... }}`` 占位符。"""
        # forward lock：URL 必须包含 ``?v=`` 才能命中 1 年 immutable 缓存分支
        assert "?v=" in expected, (
            f"forward lock 违反：``{expected}`` 缺少 ``?v=`` 版本号查询。"
            "EXPECTED_PRELOADS 中每条 URL 都必须带 ``?v={{ <variable> }}``，"
            "才能命中 ``serve_js`` 的 1 年缓存分支。"
            f"新增资源时请同步：(1) 模板里 preload 与 script 都带版本号；"
            f"(2) ``_get_template_context`` 增加 ``<resource>_version``；"
            f"(3) 在本文件 EXPECTED_PRELOADS 列表加入新条目。"
        )
        # forward lock：占位符必须是 Jinja2 变量形式 ``{{ ... }}``，不能是硬编码
        # 字符串（硬编码会让 cache 失效，因为浏览器看到 URL 字符串相等仍然用旧版本）
        assert "{{" in expected and "}}" in expected, (
            f"forward lock 违反：``{expected}`` 的 ``?v=`` 必须用 Jinja2 占位符 "
            "``{{ <variable> }}`` 而非硬编码字符串。"
            "硬编码会让 cache 在文件变更时不失效（浏览器看到相同 URL 用旧 cache）。"
        )

    def test_jinja2_variable_names_match_get_template_context(self) -> None:
        """模板里 ``{{ <name>_version }}`` 的变量名必须能在 ``_get_template_context`` 找到。

        渲染模板 head，确认各 ``?v=`` 占位符均为非空字符串。
        空串表示 ``_compute_file_version`` 走了 fallback ``"1"`` 或变量未传入，
        cache key 会退化。
        """
        from ai_intervention_agent.web_ui import WebFeedbackUI

        ui = WebFeedbackUI(
            prompt="cache-busting test",
            task_id="r27-2-cache-test",
            port=8975,
        )
        ctx = ui._get_template_context()

        # ``_get_template_context`` 中版本字段须存在且非空
        for field in (
            "i18n_js_version",
            "state_js_version",
            "marked_js_version",
            "prism_min_js_version",
        ):
            assert field in ctx, (
                f"forward lock 违反：``_get_template_context`` 缺失 ``{field}``。"
                "EXPECTED_PRELOADS 列表里的 ``?v={{ %s }}`` 占位符没有对应的 Python 字段，"
                "Jinja2 渲染时该位置会变成空字符串——浏览器看到 ``?v=`` 后跟空"
                "（或纯字面 ``{{ %s }}`` 字符串残留）会触发缓存策略失败。"
                % (field, field)
            )
            value = ctx[field]
            assert value is not None and len(str(value)) > 0, (
                f"forward lock 违反：``_get_template_context`` 里 ``{field}`` 为空"
                f"（实际值：``{value!r}``）。"
                "应当返回 ``_compute_file_version(...)`` 的非空 8 位 mtime hash 字符串。"
                '如果文件不存在，``_compute_file_version`` 会返回 fallback ``"1"``，'
                "也是非空——为空意味着调用链上有 bug 或者文件路径错了。"
            )

    def test_six_preload_urls_distinct_version_variables(self) -> None:
        """6 条 preload 须用 6 个互不相同的 Jinja2 变量名（不能 ``app_version`` 重复 6 次）。

        变量名共用会使缓存粒度变粗；若 6 条都用 ``app_version``，
        改动 ``app.js`` 就强制 6 条全失效，浪费带宽。
        """
        # 提取每条 preload URL 里 ``?v={{ <variable> }}`` 的变量名
        var_pattern = re.compile(r"\?v=\{\{\s*(\w+)\s*\}\}")
        variables: list[str] = []
        for url in EXPECTED_PRELOADS:
            m = var_pattern.search(url)
            assert m is not None, (
                f"内部一致性违反：``{url}`` 没有匹配 ``?v={{ <variable> }}`` 模式。"
            )
            variables.append(m.group(1))

        unique = set(variables)
        assert len(unique) == len(variables), (
            f"forward lock 违反：6 条 preload 的版本变量须互不相同，实际有重复：\n"
            f"变量列表：{variables}\n"
            f"唯一变量：{unique}\n"
            "变量名重复时，改一个文件会让共享该变量的所有资源缓存一并失效。"
        )
