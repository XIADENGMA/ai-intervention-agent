"""白字叠橙底与浅色占位文字须达 WCAG AA（4.5:1）。

提交按钮、标签、skip-link 等用 ``--primary-700`` / ``--primary-800``；
占位符用 ``--text-secondary``。解析 ``main.css`` 变量并扫规则禁 #d97757 上白字。
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

CSS_PATH = (
    Path(__file__).resolve().parents[1]
    / "src"
    / "ai_intervention_agent"
    / "static"
    / "css"
    / "main.css"
)
AA = 4.5
LIGHT_ORANGES = {"#d97757", "#c56a4c"}


def _css() -> str:
    return re.sub(r"/\*.*?\*/", "", CSS_PATH.read_text(encoding="utf-8"), flags=re.S)


def _decls(body: str) -> dict[str, str]:
    out: dict[str, str] = {}
    for declaration in body.split(";"):
        if ":" in declaration:
            name, value = declaration.split(":", 1)
            out[name.strip()] = value.replace("!important", "").strip()
    return out


def _rules(css: str) -> list[tuple[str, dict[str, str]]]:
    return [
        (" ".join(m.group(1).split()), _decls(m.group(2)))
        for m in re.finditer(r"([^{}]+)\{([^{}]*)\}", css)
    ]


def _rule(css: str, selector: str) -> dict[str, str]:
    merged: dict[str, str] = {}
    for found, decls in _rules(css):
        if found == selector:
            merged.update(decls)
    assert merged, f"no rule for {selector}"
    return merged


def _theme(css: str, theme: str) -> dict[str, str]:
    env = {k: v for k, v in _rule(css, ":root").items() if k.startswith("--")}
    if theme == "light":
        light = _rule(css, '[data-theme="light"]')
        env.update({k: v for k, v in light.items() if k.startswith("--")})
    return env


def _resolve(value: str, env: dict[str, str]) -> str:
    # 括号匹配，``rgba(...)`` 等 fallback 也会被解析
    for _ in range(10):
        start = value.find("var(")
        if start < 0:
            break
        depth = 0
        end = start + 3
        for end in range(start + 3, len(value)):
            if value[end] == "(":
                depth += 1
            elif value[end] == ")":
                depth -= 1
                if depth == 0:
                    break
        name, _, fallback = value[start + 4 : end].partition(",")
        value = (
            value[:start] + env.get(name.strip(), fallback.strip()) + value[end + 1 :]
        )
    return value.strip().lower()


def _rgba(value: str) -> tuple[float, float, float, float]:
    value = value.strip().lower()
    if value == "white":
        return (255, 255, 255, 1.0)
    if re.fullmatch(r"#[0-9a-f]{3}", value):
        value = "#" + "".join(ch * 2 for ch in value[1:])
    match = re.fullmatch(r"#([0-9a-f]{6})", value)
    if match:
        h = match.group(1)
        return (int(h[0:2], 16), int(h[2:4], 16), int(h[4:6], 16), 1.0)
    match = re.fullmatch(r"rgba?\(([^)]*)\)", value)
    assert match, f"not a colour: {value}"
    parts = [float(p) for p in match.group(1).replace(" ", "").split(",")]
    return (parts[0], parts[1], parts[2], parts[3] if len(parts) == 4 else 1.0)


def _over(top: str, below: tuple[float, float, float]) -> tuple[float, float, float]:
    r, g, b, a = _rgba(top)
    return (
        r * a + below[0] * (1 - a),
        g * a + below[1] * (1 - a),
        b * a + below[2] * (1 - a),
    )


def _solid(value: str) -> tuple[float, float, float]:
    r, g, b, a = _rgba(value)
    assert a == 1.0, f"not opaque: {value}"
    return (r, g, b)


def _luminance(rgb: tuple[float, float, float]) -> float:
    def channel(c: float) -> float:
        c = c / 255
        return c / 12.92 if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4

    r, g, b = (channel(c) for c in rgb)
    return 0.2126 * r + 0.7152 * g + 0.0722 * b


def _ratio(a: tuple[float, float, float], b: tuple[float, float, float]) -> float:
    high, low = sorted((_luminance(a), _luminance(b)), reverse=True)
    return (high + 0.05) / (low + 0.05)


# 浅色主题有一条更具体的选择器覆盖 base 规则
LIGHT_SOUND_TEXT = (
    '[data-theme="light"] .upload-btn-label, [data-theme="light"] .custom-sound-btn'
)

WHITE_ON_ORANGE = (
    ("dark", ".skip-to-content", ".skip-to-content"),
    ("light", ".skip-to-content", ".skip-to-content"),
    (
        "dark",
        ".upload-btn-label, .custom-sound-btn",
        ".upload-btn-label, .custom-sound-btn",
    ),
    (
        "light",
        ".upload-btn-label, .custom-sound-btn",
        LIGHT_SOUND_TEXT,
    ),
    (
        "dark",
        ".upload-btn-label:hover, .custom-sound-btn:not(:disabled):hover",
        ".upload-btn-label, .custom-sound-btn",
    ),
    (
        "light",
        ".upload-btn-label:hover, .custom-sound-btn:not(:disabled):hover",
        LIGHT_SOUND_TEXT,
    ),
    ("dark", ".task-tab-text.copy-flash-ok", ".task-tab-text.copy-flash-ok"),
    ("light", ".task-tab-text.copy-flash-ok", ".task-tab-text.copy-flash-ok"),
    (
        "light",
        '[data-theme="light"] .task-tab.active',
        '[data-theme="light"] .task-tab.active',
    ),
    ("light", '[data-theme="light"] #submit-btn', '[data-theme="light"] #submit-btn'),
    (
        "light",
        '[data-theme="light"] #submit-btn:hover',
        '[data-theme="light"] #submit-btn',
    ),
)


class TestWhiteOnOrange(unittest.TestCase):
    def test_every_white_text_on_orange_reaches_aa(self) -> None:
        css = _css()
        for theme, bg_selector, fg_selector in WHITE_ON_ORANGE:
            env = _theme(css, theme)
            background = _solid(_resolve(_rule(css, bg_selector)["background"], env))
            text = _solid(_resolve(_rule(css, fg_selector)["color"], env))
            with self.subTest(theme=theme, rule=bg_selector):
                self.assertGreaterEqual(_ratio(text, background), AA)

    def test_the_sound_button_hover_does_not_fade(self) -> None:
        hover = _rule(
            _css(), ".upload-btn-label:hover, .custom-sound-btn:not(:disabled):hover"
        )
        self.assertNotIn("opacity", hover)

    def test_the_countdown_number_and_the_round_badge_of_the_active_tab(self) -> None:
        css = _css()
        env = _theme(css, "light")
        tab = _solid(
            _resolve(
                _rule(css, '[data-theme="light"] .task-tab.active')["background"], env
            )
        )
        number = _rule(
            css,
            '[data-theme="light"] .task-tab.active .countdown-ring .countdown-number',
        )
        self.assertGreaterEqual(_ratio(_solid(_resolve(number["color"], env)), tab), AA)

        badge_bg = _rule(css, '[data-theme="light"] .task-tab.active .task-tab-iter')[
            "background"
        ]
        badge = _over(_resolve(badge_bg, env), tab)
        badge_text = _rule(css, ".task-tab.active .task-tab-iter")["color"]
        self.assertGreaterEqual(
            _ratio(_over(_resolve(badge_text, env), badge), badge), AA
        )

    def test_no_rule_puts_white_text_on_the_light_orange(self) -> None:
        css = _css()
        offenders = []
        for selector, decls in _rules(css):
            if (
                selector.startswith(("@", ":root"))
                or selector == '[data-theme="light"]'
            ):
                continue
            if "color" not in decls or "background" not in decls:
                continue
            for theme in ("dark", "light"):
                env = _theme(css, theme)
                text = _resolve(decls["color"], env)
                background = _resolve(decls["background"], env)
                if text in ("#fff", "#ffffff", "white") and background in LIGHT_ORANGES:
                    offenders.append((theme, selector))
        self.assertEqual(offenders, [])


class TestLightPlaceholder(unittest.TestCase):
    def test_the_answer_box_placeholder_reaches_aa_and_matches_the_other_fields(
        self,
    ) -> None:
        css = _css()
        env = _theme(css, "light")
        rule = _rule(
            css,
            '[data-theme="light"] .feedback-textarea::placeholder, [data-theme="light"] textarea::placeholder',
        )
        box = _rule(
            css,
            '[data-theme="light"] .feedback-textarea, [data-theme="light"] textarea.feedback-textarea',
        )
        placeholder = _solid(_resolve(rule["color"], env))
        self.assertGreaterEqual(
            _ratio(placeholder, _solid(_resolve(box["background"], env))), AA
        )
        other = _rule(css, '[data-theme="light"] ::placeholder')["color"]
        self.assertEqual(_resolve(rule["color"], env), _resolve(other, env))


if __name__ == "__main__":
    unittest.main()
