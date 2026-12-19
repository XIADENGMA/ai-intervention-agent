"""``offline.html``：插画、文案与 Service Worker 缓存契约。

页面没有卡片：标题上方是一块没有底色的方形画布，播放 ``/static/lottie/overview.json``（播放器的
行为见 ``test_offline_art_plays_the_overview_lottie_r1128``），不再是 Wi-Fi 图标，也不再是信标；
CSS 里没有循环动画；三语标题与按钮无 ``hint``；按钮不在页面打开时抢焦点（没有 ``autofocus``），
键盘用户按 Tab 仍看得到焦点环；线稿与页面底色、``.brand`` 与页面底色的对比度 ≥ 4.5:1；
``OFFLINE_CACHE_NAME`` 版本 ≥ 2，``offline.min.js`` 与源一致。
"""

from __future__ import annotations

import re
from pathlib import Path

import pytest

REPO_ROOT = Path(__file__).resolve().parent.parent
PACKAGE = REPO_ROOT / "src" / "ai_intervention_agent"
PAGE = PACKAGE / "templates" / "offline.html"
SERVICE_WORKER = PACKAGE / "static" / "js" / "notification-service-worker.js"
SERVICE_WORKER_MIN = PACKAGE / "static" / "js" / "notification-service-worker.min.js"

LANGS = ["en", "zh-CN", "zh-TW"]
PRODUCT = "AI Intervention Agent"
TITLE = {
    "en": "Hang on, the service isn't back yet",
    "zh-CN": "稍等，服务还没回来",
    "zh-TW": "稍等，服務還沒回來",
}
RETRY = {
    "en": "Try again",
    "zh-CN": "再试试",
    "zh-TW": "再試試",
}
MESSAGE_KEYS = {"docTitle", "title", "retry", "retrying", "online", "back"}
OLD_PHRASES = [
    "无法连接到",
    "無法連接到",
    "Can't reach AI Intervention Agent",
    "设备当前处于离线状态",
    "裝置目前處於離線狀態",
    "may be stopped, or your device is offline",
    "服务可能已停止",
    "服務可能已停止",
]
MIN_CONTRAST = 4.5


# --------------------------------------------------------------------------- helpers


def _page() -> str:
    return PAGE.read_text(encoding="utf-8")


def _css() -> str:
    match = re.search(r"<style>(.*?)</style>", _page(), flags=re.S)
    assert match, "离线页里找不到 <style>"
    return match.group(1)


def _strip_comments(css: str) -> str:
    return re.sub(r"/\*.*?\*/", "", css, flags=re.S)


def _declarations(block: str) -> dict[str, str]:
    found: dict[str, str] = {}
    for part in block.split(";"):
        if ":" in part:
            name, value = part.split(":", 1)
            found[name.strip()] = " ".join(value.split())
    return found


def _rules(css: str) -> list[tuple[str, dict[str, str]]]:
    """(选择器, {属性: 值})，去掉注释；``@media`` 里的规则也会被取到。"""
    css = _strip_comments(css)
    return [
        (" ".join(m.group(1).split()), _declarations(m.group(2)))
        for m in re.finditer(r"([^{}]+)\{([^{}]*)\}", css)
    ]


def _balanced(css: str, start: int) -> str:
    """``start`` 是一个 ``{`` 之后的位置；返回配对的 ``}`` 之前的内容。"""
    depth = 1
    for idx in range(start, len(css)):
        depth += (css[idx] == "{") - (css[idx] == "}")
        if depth == 0:
            return css[start:idx]
    raise AssertionError("unbalanced braces")


def _without_at_rules(css: str) -> str:
    """去掉 ``@media`` 和 ``@keyframes`` 整块，只剩顶层规则。"""
    css = _strip_comments(css)
    out: list[str] = []
    pos = 0
    for m in re.finditer(r"@(?:media|keyframes)\b[^{]*\{", css):
        if m.start() < pos:
            continue
        out.append(css[pos : m.start()])
        pos = m.end() + len(_balanced(css, m.end())) + 1
    out.append(css[pos:])
    return "".join(out)


def _top_level_rules(css: str) -> dict[str, dict[str, str]]:
    merged: dict[str, dict[str, str]] = {}
    for selector, declarations in _rules(_without_at_rules(css)):
        merged.setdefault(selector, {}).update(declarations)
    return merged


def _reduced_motion_rules(css: str) -> list[tuple[str, dict[str, str]]]:
    css = _strip_comments(css)
    found: list[tuple[str, dict[str, str]]] = []
    pattern = r"@media\s*\(\s*prefers-reduced-motion\s*:\s*reduce\s*\)\s*\{"
    for m in re.finditer(pattern, css):
        found.extend(_rules(_balanced(css, m.end())))
    return found


def _messages() -> dict[str, dict[str, str]]:
    """内联的 ``MESSAGES`` 对象，``{语言: {键：文字}}``。"""
    page = _page()
    start = page.index("var MESSAGES = {") + len("var MESSAGES = {")
    body = _balanced(page, start)
    found: dict[str, dict[str, str]] = {}
    for lang in LANGS:
        match = re.search(
            rf'(?:"{re.escape(lang)}"|\b{re.escape(lang)})\s*:\s*\{{', body
        )
        assert match, f"MESSAGES 里没有 {lang}"
        block = _balanced(body, match.end())
        found[lang] = dict(re.findall(r'(\w+):\s*"((?:[^"\\]|\\.)*)"', block))
    return found


def _service_worker_cache_name(path: Path) -> str:
    match = re.search(
        r"OFFLINE_CACHE_NAME\s*=\s*'([^']+)'", path.read_text(encoding="utf-8")
    )
    assert match, f"{path.name}: 找不到 OFFLINE_CACHE_NAME"
    return match.group(1)


# --- colour maths (WCAG 2.x) ---


def _hex(value: str) -> tuple[int, int, int]:
    match = re.fullmatch(r"#([0-9a-fA-F]{6})", value.strip())
    assert match, f"not a #rrggbb colour: {value!r}"
    raw = match.group(1)
    return int(raw[0:2], 16), int(raw[2:4], 16), int(raw[4:6], 16)


def _luminance(rgb: tuple[float, float, float]) -> float:
    def channel(c: float) -> float:
        c /= 255
        return c / 12.92 if c <= 0.03928 else ((c + 0.055) / 1.055) ** 2.4

    r, g, b = (channel(c) for c in rgb)
    return 0.2126 * r + 0.7152 * g + 0.0722 * b


def _contrast(a: tuple[float, float, float], b: tuple[float, float, float]) -> float:
    la, lb = sorted((_luminance(a), _luminance(b)), reverse=True)
    return (la + 0.05) / (lb + 0.05)


def _theme_tokens() -> dict[str, dict[str, str]]:
    """三套主题的 token：深色（``:root``）、手动浅色、跟随系统的浅色。

    浅色只重写它改的几项，其余继承 ``:root``：每一套都是 ``:root`` 加上自己的覆盖。
    """
    rules = _rules(_css())
    root: dict[str, str] = {}
    for selector, declarations in rules:
        if selector == ":root":
            root.update(declarations)
    wanted = {
        "dark": None,
        "light": '[data-theme="light"]',
        "system light": ":root:not([data-theme])",
    }
    tokens: dict[str, dict[str, str]] = {}
    for name, override in wanted.items():
        merged = dict(root)
        for selector, declarations in rules:
            if override is not None and selector == override:
                merged.update(declarations)
        assert "--bg-secondary" in merged and "--text-secondary" in merged, name
        tokens[name] = merged
    return tokens


def _resolve(tokens: dict[str, str], value: str) -> tuple[int, int, int]:
    """``var(--x)`` 一路解到 ``#rrggbb``。"""
    value = value.strip()
    while match := re.fullmatch(r"var\((--[\w-]+)\)", value):
        value = tokens[match.group(1)].strip()
    return _hex(value)


def _script() -> str:
    match = re.search(
        r'<script\s+nonce="\{\{\s*csp_nonce\s*\}\}">\s*(.*?)\s*</script>',
        _page(),
        flags=re.S,
    )
    assert match, "离线页里找不到带 CSP nonce 的内联脚本"
    return match.group(1)


def _art_markup() -> str:
    match = re.search(
        r'<div\b[^>]*\bid="art"[^>]*>.*?</svg>\s*</div>', _page(), flags=re.S
    )
    assert match, "离线页里找不到 div#art（画布加静态兜底图）"
    return match.group(0)


# --------------------------------------------------------------------------- art


class TestArt:
    def test_the_art_is_a_decorative_canvas_and_the_page_has_no_card(self) -> None:
        markup = _art_markup()
        opening = re.match(r"<div\b[^>]*>", markup)
        assert opening and 'aria-hidden="true"' in opening.group(0), (
            "插画是装饰，要 aria-hidden"
        )
        assert re.search(r'<canvas\b[^>]*\bid="art-canvas"', markup)
        rules = _top_level_rules(_css())
        art = rules[".art"]
        for property_ in ("background", "border", "box-shadow", "border-radius"):
            assert property_ not in art, (
                f"画布直接坐在页面底色上：.art 不该有 {property_}"
            )
        assert ".card" not in rules and 'class="card"' not in _page(), "页面没有卡片"

    def test_nothing_is_crossed_out_and_the_wifi_icon_is_gone(self) -> None:
        page = _page()
        assert "<line" not in page, (
            "不该有斜线：旧图标靠一条斜线把整个 wifi 划掉，看上去像报错"
        )
        assert "offline-wave" not in page
        assert 'class="wave' not in page
        assert "beacon" not in page, "信标（同心圆加波纹）已换成插画"

    def test_the_art_is_square_and_shrinks_with_the_window(self) -> None:
        art = _top_level_rules(_css())[".art"]
        assert art["width"] == art["height"], "方形"
        assert art["width"] == "min(20rem, 80vw, 40vh)", (
            "窄屏按宽度缩，矮屏（手机横放）按高度缩，标题和按钮不被挤出屏幕"
        )
        canvas = _top_level_rules(_css())[".art-canvas"]
        assert canvas["width"] == "100%" and canvas["height"] == "100%"

    def test_the_canvas_shows_after_the_first_frame_and_the_still_picture_only_on_failure(
        self,
    ) -> None:
        rules = _top_level_rules(_css())
        assert rules[".art-canvas"]["visibility"] == "hidden"
        assert rules[".art.is-ready .art-canvas"]["visibility"] == "visible"
        assert rules[".art-fallback"]["display"] == "none"
        assert rules[".art.is-failed .art-fallback"]["display"] == "block"

    def test_the_still_picture_is_drawn_with_the_two_colours_of_the_art(self) -> None:
        markup = _art_markup()
        svg = re.search(r"<svg\b.*?</svg>", markup, flags=re.S)
        assert svg and 'class="art-fallback"' in svg.group(0)
        assert 'stroke="currentColor"' in svg.group(0), "线稿的颜色是 .art 的 color"
        assert 'class="art-accent"' in svg.group(0)
        rules = _top_level_rules(_css())
        assert rules[".art"]["color"] == "var(--art-ink)"
        assert rules[".art-accent"]["fill"] == "var(--art-accent)"

    def test_the_canvas_reads_its_colours_from_two_hidden_swatches(self) -> None:
        page = _page()
        assert 'id="swatch-ink"' in page and 'id="swatch-accent"' in page
        rules = _top_level_rules(_css())
        assert rules[".swatch"]["display"] == "none"
        assert rules[".swatch-ink"]["color"] == "var(--art-ink)"
        assert rules[".swatch-accent"]["color"] == "var(--art-accent)"
        forced = _forced_colors_rules(_css())
        assert forced[".swatch-accent"]["color"] == "LinkText", (
            "强制颜色下强调色用系统色，线稿的颜色浏览器自己换成 CanvasText"
        )

    def test_the_two_colours_of_the_art_are_the_text_colour_and_the_brand_orange(
        self,
    ) -> None:
        for theme, tokens in _theme_tokens().items():
            assert _resolve(tokens, tokens["--art-ink"]) == _resolve(
                tokens, "var(--text-primary)"
            ), theme
            assert _resolve(tokens, tokens["--art-accent"]) == _hex("#d97757"), theme

    @pytest.mark.parametrize("theme", ["dark", "light", "system light"])
    def test_the_line_art_stands_out_from_the_page(self, theme: str) -> None:
        rules = _top_level_rules(_css())
        tokens = _theme_tokens()[theme]
        ink = _resolve(tokens, tokens["--art-ink"])
        page = _resolve(tokens, rules["body"]["background"])
        ratio = _contrast(ink, page)
        assert ratio >= MIN_CONTRAST, (
            f"{theme}: 线稿与页面底色的对比度 {ratio:.2f}:1，低于 {MIN_CONTRAST}:1"
        )

    def test_the_file_of_the_art_is_a_shipped_lottie_with_both_compressed_copies(
        self,
    ) -> None:
        named = re.search(r'var ART_URL = "([^"]+)";', _script())
        assert named, "脚本里找不到 ART_URL"
        path = PACKAGE / named.group(1).removeprefix("/")
        assert path.is_file(), f"{named.group(1)} 不在包里"
        assert named.group(1).startswith("/static/lottie/")
        for suffix in (".br", ".gz"):
            assert path.with_name(path.name + suffix).is_file(), suffix


def _forced_colors_rules(css: str) -> dict[str, dict[str, str]]:
    css = _strip_comments(css)
    found: dict[str, dict[str, str]] = {}
    for m in re.finditer(r"@media\s*\(\s*forced-colors\s*:\s*active\s*\)\s*\{", css):
        for selector, declarations in _rules(_balanced(css, m.end())):
            found.setdefault(selector, {}).update(declarations)
    return found


def _short_screen_rules(css: str) -> dict[str, dict[str, str]]:
    css = _strip_comments(css)
    found: dict[str, dict[str, str]] = {}
    for m in re.finditer(r"@media\s*\(\s*max-height\s*:\s*30rem\s*\)\s*\{", css):
        for selector, declarations in _rules(_balanced(css, m.end())):
            found.setdefault(selector, {}).update(declarations)
    return found


# --------------------------------------------------------------------------- small screens


class TestSmallScreens:
    """手机横放、字号放大到两倍：不裁掉底部那一行，也不出现横向滚动。"""

    def test_the_column_cannot_grow_wider_than_the_window(self) -> None:
        body = _top_level_rules(_css())["body"]
        assert body["display"] == "grid"
        assert body["grid-template-columns"] == "minmax(0, 1fr)", (
            "不写这一行，轨道按最宽的内容撑开：字号到两倍时按钮的最小宽度加内边距比窄屏还宽，"
            "整页多出一截横向滚动"
        )

    def test_the_button_can_be_as_narrow_as_the_column(self) -> None:
        button = _top_level_rules(_css())["button"]
        assert button["min-width"] == "min(9.5rem, 100%)", (
            "min-width 压过 max-width：固定 9.5rem 的按钮在窄栏里只能溢出"
        )

    def test_a_short_screen_gets_a_smaller_picture_and_smaller_gaps(self) -> None:
        short = _short_screen_rules(_css())
        assert set(short) == {".stage", ".art", "h1", ".brand"}, (
            "矮屏只收插画和间距，标题、按钮、产品名都不隐藏"
        )
        art = short[".art"]
        assert art["width"] == art["height"] == "min(20rem, 80vw, 32vh)", (
            "仍是方形，仍随窗口宽度缩，只是按高度缩得更多"
        )
        top = _top_level_rules(_css())
        assert top[".art"]["width"] == "min(20rem, 80vw, 40vh)", "平常的大小不变"
        assert top[".art"]["margin"] == "0 0 0.75rem"
        assert art["margin-bottom"] == "0.5rem"
        assert short[".stage"]["padding-top"] == "1rem"
        assert short["h1"]["margin-bottom"] == "1rem"
        assert short[".brand"]["padding"] == "0.5rem 1.5rem 0.75rem"
        for rules in short.values():
            assert not {"display", "visibility", "position"} & set(rules), (
                "矮屏里没有东西被藏起来或挪走"
            )

    def test_the_short_screen_rules_come_after_the_rules_they_override(self) -> None:
        css = _strip_comments(_css())
        media = css.index("@media (max-height: 30rem)")
        for selector in (".stage {", ".art {", "h1 {", ".brand {"):
            assert css.index(selector) < media, (
                f"{selector.strip(' {')} 的平常规则要写在矮屏规则前面，否则矮屏规则被盖掉"
            )


# --------------------------------------------------------------------------- motion


class TestMotion:
    def test_the_style_sheet_starts_no_animation_of_its_own(self) -> None:
        css = _strip_comments(_css())
        assert "@keyframes" not in css, "插画由脚本逐帧画，样式表里不循环播放"
        for selector, declarations in _rules(css):
            assert "animation" not in declarations, selector

    def test_every_transition_is_taken_away_for_reduced_motion(self) -> None:
        moving = {
            selector
            for selector, declarations in _top_level_rules(_css()).items()
            if "transition" in declarations
        }
        assert moving == {"button"}
        still = {
            selector
            for selector, declarations in _reduced_motion_rules(_css())
            if declarations.get("transition") == "none"
        }
        assert moving <= still, f"减少动态效果时仍有渐变：{sorted(moving - still)}"

    def test_reduced_motion_does_not_press_the_button(self) -> None:
        pressed = _top_level_rules(_css())["button:active"]
        assert pressed["transform"] == "scale(0.97)"
        still = dict(_reduced_motion_rules(_css()))
        assert still["button:active"]["transform"] == "none"

    def test_the_script_uses_no_web_animation(self) -> None:
        # 画布一帧一帧画；页面里没有别的会动的东西。
        assert ".animate(" not in _script()
        assert "requestAnimationFrame" not in _script(), (
            "12 帧每秒的画面用定时器，不用每秒 60 次的 rAF"
        )

    def test_reduced_motion_stops_on_one_frame_before_any_timer_is_set(self) -> None:
        play = _script()[_script().index("function playArt(") :]
        play = play[: play.index("function repaintArt(")]
        assert play.index("prefersReducedMotion()") < play.index("tickArt()")
        branch = play[play.index("prefersReducedMotion()") : play.index("tickArt()")]
        assert "return;" in branch, "减少动态效果时在起定时器之前就返回"


# --------------------------------------------------------------------------- focus


class TestFocus:
    def test_the_button_does_not_take_the_focus_when_the_page_opens(self) -> None:
        # 页面一打开，按钮外面就多一圈焦点环，看起来像两层边框。页面自己会重连，按钮只是备用，
        # 键盘用户按一下 Tab 就到它。
        button = re.search(r'<button\s+id="retry-btn"[^>]*>', _page())
        assert button
        assert "autofocus" not in button.group(0)

    def test_a_keyboard_user_still_sees_a_ring_on_the_button(self) -> None:
        ring = _top_level_rules(_css())["button:focus-visible"]
        assert ring["outline"].startswith("2px solid")
        assert ring["outline-offset"]


# --------------------------------------------------------------------------- copy


class TestCopy:
    @pytest.mark.parametrize("lang", LANGS)
    def test_the_page_says_the_chosen_words(self, lang: str) -> None:
        messages = _messages()[lang]
        assert messages["title"] == TITLE[lang]
        assert messages["retry"] == RETRY[lang]

    def test_the_static_english_is_the_inline_english(self) -> None:
        # 脚本没跑起来时，页面里写死的英文就是用户看到的。
        page = _page()
        title = re.search(
            r'<h1\s+id="offline-title"[^>]*>\s*(.*?)\s*</h1>', page, flags=re.S
        )
        button = re.search(
            r'<button\s+id="retry-btn"[^>]*>\s*(.*?)\s*</button>', page, flags=re.S
        )
        assert title and button
        assert title.group(1) == TITLE["en"]
        assert button.group(1) == RETRY["en"]

    def test_there_is_no_explanatory_paragraph(self) -> None:
        page = _page()
        assert 'class="hint"' not in page
        assert "offline-hint" not in page
        assert not re.search(r"\.hint\b", _css())
        assert "T.hint" not in page
        for lang, messages in _messages().items():
            assert "hint" not in messages, f"{lang}: MESSAGES 里不该再有 hint"

    @pytest.mark.parametrize("phrase", OLD_PHRASES)
    def test_the_old_cold_wording_is_gone(self, phrase: str) -> None:
        assert phrase not in _page()

    def test_every_language_has_the_same_keys(self) -> None:
        for lang, messages in _messages().items():
            assert set(messages) == MESSAGE_KEYS, f"{lang}: {sorted(messages)}"

    def test_traditional_chinese_is_not_a_copy_of_simplified(self) -> None:
        messages = _messages()
        for key in ("title", "retry"):
            assert messages["zh-TW"][key] != messages["zh-CN"][key]

    def test_the_tab_title_still_names_the_product(self) -> None:
        for lang, messages in _messages().items():
            assert PRODUCT in messages["docTitle"], lang
        head = re.search(r"<title>(.*?)</title>", _page(), flags=re.S)
        assert head and PRODUCT in head.group(1)

    def test_the_heading_wraps_in_balanced_lines(self) -> None:
        assert _top_level_rules(_css())["h1"].get("text-wrap") == "balance"


# --------------------------------------------------------------------------- brand line


class TestBrandLine:
    def test_the_product_name_is_the_last_line_of_the_page(self) -> None:
        body = re.search(r"<body>(.*)</body>", _page(), flags=re.S)
        assert body
        before_script = body.group(1)[: body.group(1).index("<script")].rstrip()
        assert before_script.endswith(f'<footer class="brand">{PRODUCT}</footer>'), (
            "页面底部一行产品名小字（标题不带产品名）"
        )

    @pytest.mark.parametrize("theme", ["dark", "light", "system light"])
    def test_the_brand_line_is_readable(self, theme: str) -> None:
        rules = _top_level_rules(_css())
        brand = rules[".brand"]
        tokens = _theme_tokens()[theme]

        text = _resolve(tokens, brand["color"])
        # 没有卡片：小字直接坐在页面底色上。
        background = _resolve(tokens, rules["body"]["background"])

        # opacity 会把文字和底色混在一起，对比度跟着降低。
        opacity = float(brand.get("opacity", "1"))
        blended = (
            opacity * text[0] + (1 - opacity) * background[0],
            opacity * text[1] + (1 - opacity) * background[1],
            opacity * text[2] + (1 - opacity) * background[2],
        )
        ratio = _contrast(blended, background)
        assert ratio >= MIN_CONTRAST, (
            f"{theme}: 产品名小字与页面底色的对比度 {ratio:.2f}:1，低于 {MIN_CONTRAST}:1"
        )


# --------------------------------------------------------------------------- service worker


class TestServiceWorkerCache:
    @pytest.mark.parametrize(
        "path", [SERVICE_WORKER, SERVICE_WORKER_MIN], ids=lambda p: p.name
    )
    def test_the_offline_copy_is_cached_under_a_new_name(self, path: Path) -> None:
        name = _service_worker_cache_name(path)
        match = re.fullmatch(r"aiia-offline-v(\d+)", name)
        assert match, name
        assert int(match.group(1)) >= 2, (
            "v1 里存着旧的离线页（被划掉的 wifi）；脚本不变的话已装过的浏览器不会重新安装、"
            "也就不会抓新页，缓存名必须比 v1 新"
        )

    def test_the_minified_worker_names_the_same_cache(self) -> None:
        assert _service_worker_cache_name(
            SERVICE_WORKER_MIN
        ) == _service_worker_cache_name(SERVICE_WORKER)
