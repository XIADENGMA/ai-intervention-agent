"""R992 回归护栏：按层叠算出元素实际用到的颜色，再查 WCAG AA（4.5:1）。

背景：R979 / R983 只看同一条规则里同时写着的前景和背景。浅色主题有一条
``[data-theme="light"] … label, … button, … span { color: var(--text-primary) }``，它比单个类名更具体：
R979 把“上传音频”“试听”换成深橙底（配白字 4.86:1）以后，浅色主题里它们其实是深色字配深橙（3.79:1，
之前配 #d97757 是 5.90:1）。重拍 README 截图时在浏览器里逐个元素量出来的还有：“移除”按钮浅色是
深色字配 #b03d38（3.13:1），深色是白字配 #f87171（2.77:1），悬停时还被通用的悬停规则染成橙色；浅色
主题的音量数值是 #b0aea5 的渐变字（2.09:1），深色的渐变尾端约 3.2:1；代码高亮在浅色主题有十几种
token 不到 4.5:1（品牌橙 2.79:1、注释 4.30:1），另有九种 token 浅色主题没有覆盖、沿用深色配色
（#f8f8f2、#a6e22e 等，在浅色底上几乎看不见），深色主题的 #f92672 是 4.01:1。

用户选定（22A / 23A / 24A / 25A）：这组填充按钮在浅色主题也用白字；“移除”两种主题都是 #b03d38 配白字，
悬停换更深的红；音量数值改成实色（浅色用 ``--text-secondary``）；代码高亮换成色相最接近的合格色。

测试只解析顶层规则（``@media`` 里的不算），按 ``!important``、优先级、先后顺序选出生效的声明，``color``
没有声明时向上继承；背景沿祖先链逐层叠加到第一层不透明的为止。元素和祖先链照页面里实际的 DOM 写。
"""

from __future__ import annotations

import functools
import re
import unittest
from dataclasses import dataclass
from pathlib import Path

from tests.test_white_on_orange_contrast_r979 import (
    _css,
    _over,
    _ratio,
    _resolve,
    _rgba,
    _theme,
)

CSS_DIR = (
    Path(__file__).resolve().parents[1]
    / "src"
    / "ai_intervention_agent"
    / "static"
    / "css"
)
AA = 4.5
THEMES = ("dark", "light")


@dataclass(frozen=True)
class El:
    tag: str
    id: str = ""
    classes: frozenset[str] = frozenset()
    states: frozenset[str] = frozenset()
    attrs: tuple[tuple[str, str], ...] = ()


def _el(
    spec: str, states: tuple[str, ...] = (), attrs: dict[str, str] | None = None
) -> El:
    tag = re.match(r"[a-z][\w-]*", spec)
    ident = re.search(r"#([\w-]+)", spec)
    return El(
        tag=tag.group(0) if tag else "div",
        id=ident.group(1) if ident else "",
        classes=frozenset(re.findall(r"\.([\w-]+)", spec)),
        states=frozenset(states),
        attrs=tuple(sorted((attrs or {}).items())),
    )


def _chain(*specs: str, theme: str, states: tuple[str, ...] = ()) -> list[El]:
    return [
        _el(specs[0], states),
        *(_el(s) for s in specs[1:]),
        _el("body"),
        _el("html", attrs={"data-theme": theme}),
    ]


SETTINGS = (
    "div.setting-subgroup",
    "div.setting-group",
    "div.settings-body",
    "div.settings-content",
    "div#settings-panel.settings-panel",
    "div.container",
)
SOUND_ROW = (
    "div.custom-sound-controls",
    "div.setting-item.custom-sound-row",
    *SETTINGS,
)
SOUND_BUTTONS = {
    "upload": "label.upload-btn-label",
    "test": "button#custom-sound-test.custom-sound-btn",
    "remove": "button#custom-sound-clear.custom-sound-btn.custom-sound-btn-danger",
}
VOLUME = ("span.volume-value", "label.setting-label", "div.setting-item", *SETTINGS)
CODE = (
    "code.language-javascript",
    "pre.language-javascript",
    "div.code-block-container",
    "div#description.description.markdown-content.tex2jax_ignore",
    "div.feedback-group",
    "div#content-container.content",
    "div.container",
)


def _split(text: str, sep: str) -> list[str]:
    parts, depth, quote, start = [], 0, "", 0
    for i, ch in enumerate(text):
        if quote:
            quote = "" if ch == quote else quote
        elif ch in "\"'":
            quote = ch
        elif ch in "([":
            depth += 1
        elif ch in ")]":
            depth -= 1
        elif ch == sep and depth == 0:
            parts.append(text[start:i])
            start = i + 1
    parts.append(text[start:])
    return [p.strip() for p in parts if p.strip()]


def _top_rules(css: str) -> list[tuple[list[str], dict[str, tuple[str, bool]]]]:
    rules: list[tuple[list[str], dict[str, tuple[str, bool]]]] = []
    depth, start, i = 0, 0, 0
    while i < len(css):
        ch = css[i]
        if ch == "{":
            prelude = css[start:i].strip()
            if depth == 0 and not prelude.startswith("@"):
                end = css.index("}", i)
                decls: dict[str, tuple[str, bool]] = {}
                for item in _split(css[i + 1 : end], ";"):
                    name, _, value = item.partition(":")
                    decls[name.strip().lower()] = (
                        value.replace("!important", "").strip(),
                        "!important" in value,
                    )
                rules.append((_split(" ".join(prelude.split()), ","), decls))
                i = start = end + 1
                continue
            depth += 1
            start = i + 1
        elif ch == "}":
            depth -= 1
            start = i + 1
        elif ch == ";" and depth == 0:
            start = i + 1
        i += 1
    return rules


def _strip(text: str) -> str:
    return re.sub(r"/\*.*?\*/", "", text, flags=re.S)


@functools.cache
def _sheets() -> tuple[tuple[list[str], dict[str, tuple[str, bool]]], ...]:
    prism = _strip((CSS_DIR / "prism.css").read_text(encoding="utf-8"))
    return tuple(_top_rules(prism) + _top_rules(_css()))


@functools.cache
def _env(theme: str) -> dict[str, str]:
    return _theme(_css(), theme)


def _specificity(selector: str) -> tuple[int, int, int]:
    s = re.sub(r":not\(([^()]*)\)", r" \1", selector)
    s = re.sub(r"\[[^\]]*\]", " .attr ", s)
    elements = len(re.findall(r"::[\w-]+", s))
    s = re.sub(r"::[\w-]+", " ", s)
    ids = len(re.findall(r"#[\w-]+", s))
    classes = len(re.findall(r"\.[\w-]+", s)) + len(re.findall(r":[\w-]+", s))
    types = len(re.findall(r"(?:^|[\s>+~])([a-zA-Z][\w-]*)", s)) + elements
    return (ids, classes, types)


TOKEN = re.compile(
    r"(?P<tag>^[a-zA-Z][\w-]*|^\*)|#(?P<id>[\w-]+)|\.(?P<cls>[\w-]+)"
    r"|\[(?P<attr>[\w-]+)(?:(?P<op>[*^$]?=)\"?(?P<val>[^\"\]]*)\"?)?\]"
    r"|::(?P<pel>[\w-]+)|:not\((?P<neg>[^()]*)\)|:(?P<pc>[\w-]+)"
)


@functools.cache
def _compound(sel: str, el: El) -> bool:
    pos = 0
    attrs = dict(el.attrs)
    attrs["class"] = " ".join(sorted(el.classes))
    while pos < len(sel):
        m = TOKEN.match(sel, pos)
        if not m or m.end() == pos:
            return False
        pos = m.end()
        if m.group("tag"):
            if m.group("tag") not in ("*", el.tag):
                return False
        elif m.group("id"):
            if m.group("id") != el.id:
                return False
        elif m.group("cls"):
            if m.group("cls") not in el.classes:
                return False
        elif m.group("attr"):
            have = attrs.get(m.group("attr"))
            want, op = m.group("val"), m.group("op")
            if have is None or (op == "=" and have != want):
                return False
            if op == "*=" and want not in have:
                return False
            if op in ("^=", "$="):
                return False
        elif m.group("pel"):
            return False
        elif m.group("neg") is not None:
            if _compound(m.group("neg"), el):
                return False
        else:
            pc = m.group("pc")
            if pc in ("hover", "active", "focus", "focus-visible", "disabled"):
                if pc not in el.states:
                    return False
            elif pc == "enabled":
                if "disabled" in el.states:
                    return False
            elif pc == "root":
                if el.tag != "html":
                    return False
            else:
                return False
    return True


def _matches(selector: str, chain: list[El], index: int) -> bool:
    if re.search(r"[+~]", selector):
        return False
    compounds = selector.replace(">", " ").split()
    if not compounds or not _compound(compounds[-1], chain[index]):
        return False
    up = index + 1
    for compound in reversed(compounds[:-1]):
        while up < len(chain) and not _compound(compound, chain[up]):
            up += 1
        if up == len(chain):
            return False
        up += 1
    return True


def _declared(rules, chain: list[El], index: int, names: tuple[str, ...]) -> str | None:
    best = None
    for order, (selectors, decls) in enumerate(rules):
        for name in names:
            if name not in decls:
                continue
            value, important = decls[name]
            for selector in selectors:
                if _matches(selector, chain, index):
                    key = (important, _specificity(selector), order)
                    if best is None or key > best[0]:
                        best = (key, value)
    return None if best is None else best[1]


def _colour(rules, chain: list[El], env: dict[str, str], index: int = 0) -> str:
    for i in range(index, len(chain)):
        value = _declared(rules, chain, i, ("color",))
        if value is not None and value.lower() != "inherit":
            return _resolve(value, env)
    raise AssertionError("no colour anywhere up the chain")


def _paint(value: str | None, env: dict[str, str]) -> str:
    if value is None:
        return "transparent"
    value = _resolve(value, env)
    if "gradient" in value:
        # A gradient counts as its most opaque stop.
        stops = re.findall(r"rgba?\([^)]*\)|#[0-9a-f]{6}\b|#[0-9a-f]{3}\b", value)
        assert stops, f"a gradient without colour stops: {value}"
        value = max(stops, key=lambda stop: _rgba(stop)[3])
    return "transparent" if value in ("none", "transparent") else value


def _backdrop(
    rules, chain: list[El], env: dict[str, str]
) -> tuple[float, float, float]:
    layers = []
    for i in range(len(chain)):
        paint = _paint(
            _declared(rules, chain, i, ("background", "background-color")), env
        )
        if paint == "transparent" or _rgba(paint)[3] == 0:
            continue
        layers.append(paint)
        if _rgba(paint)[3] == 1.0:
            break
    else:
        raise AssertionError("no opaque background up the chain")
    colour = _rgba(layers[-1])[:3]
    for paint in reversed(layers[:-1]):
        colour = _over(paint, colour)
    return colour


def _contrast(rules, chain: list[El], theme: str) -> float:
    env = _env(theme)
    backdrop = _backdrop(rules, chain, env)
    return _ratio(_over(_colour(rules, chain, env), backdrop), backdrop)


class TestTheSoundButtons(unittest.TestCase):
    def test_each_button_reaches_aa_in_both_themes_and_when_hovered(self) -> None:
        rules = _sheets()
        for theme in THEMES:
            for name, spec in SOUND_BUTTONS.items():
                for states in ((), ("hover",)):
                    chain = _chain(spec, *SOUND_ROW, theme=theme, states=states)
                    with self.subTest(theme=theme, button=name, states=states):
                        self.assertGreaterEqual(_contrast(rules, chain, theme), AA)

    def test_the_remove_button_is_the_deep_red_and_stays_red_when_hovered(self) -> None:
        rules = _sheets()
        for theme in THEMES:
            env = _env(theme)
            for states, token in (((), "--error-700"), (("hover",), "--error-800")):
                chain = _chain(
                    SOUND_BUTTONS["remove"], *SOUND_ROW, theme=theme, states=states
                )
                paint = _paint(_declared(rules, chain, 0, ("background",)), env)
                with self.subTest(theme=theme, states=states):
                    self.assertEqual(paint, env[token].lower())


class TestTheVolumeValue(unittest.TestCase):
    def test_the_number_is_solid_text_that_reaches_aa_in_both_themes(self) -> None:
        rules = _sheets()
        for theme in THEMES:
            chain = _chain(*VOLUME, theme=theme)
            fill = _declared(rules, chain, 0, ("-webkit-text-fill-color",))
            with self.subTest(theme=theme):
                self.assertNotEqual((fill or "").lower(), "transparent")
                self.assertGreaterEqual(_contrast(rules, chain, theme), AA)


class TestTheCodeColours(unittest.TestCase):
    def _tokens(self) -> set[str]:
        names: set[str] = set()
        for selectors, decls in _sheets():
            if "color" in decls:
                for selector in selectors:
                    names.update(re.findall(r"\.token\.([\w-]+)$", selector))
        return names

    def test_the_token_list_covers_what_the_upstream_theme_colours(self) -> None:
        self.assertGreaterEqual(
            self._tokens(), {"keyword", "comment", "deleted", "entity", "url", "char"}
        )

    def test_every_token_colour_reaches_aa_in_both_themes(self) -> None:
        rules = _sheets()
        for theme in THEMES:
            for token in sorted(self._tokens()):
                chain = _chain(f"span.token.{token}", *CODE, theme=theme)
                with self.subTest(theme=theme, token=token):
                    self.assertGreaterEqual(_contrast(rules, chain, theme), AA)

    def test_plain_code_text_reaches_aa_in_both_themes(self) -> None:
        rules = _sheets()
        for theme in THEMES:
            with self.subTest(theme=theme):
                chain = _chain(*CODE, theme=theme)
                self.assertGreaterEqual(_contrast(rules, chain, theme), AA)


class TestTheResolverAgreesWithTheBrowser(unittest.TestCase):
    """Values read from the page in the browser while R992 was made (Chrome 156)."""

    def test_the_backgrounds_it_composes(self) -> None:
        rules = _sheets()
        for theme, chain, expected in (
            ("light", _chain(*CODE[1:], theme="light"), (245, 242, 233)),
            ("dark", _chain(*CODE[1:], theme="dark"), (38, 38, 36)),
            ("light", _chain(*SETTINGS, theme="light"), (248, 248, 245)),
        ):
            got = _backdrop(rules, chain, _env(theme))
            with self.subTest(theme=theme, element=chain[0]):
                self.assertEqual(tuple(round(c) for c in got), expected)


if __name__ == "__main__":
    unittest.main()
