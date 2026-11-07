"""R1027 — the toast has an edge, and every theme token the page uses is defined.

``_showToast`` in ``app.js`` (the pill that says "Submitted", "Copied", a warning …) styles itself
inline with the theme's variables, and two of them were never defined anywhere::

    boxShadow: "0 4px 16px var(--shadow-color)",
    border: "1px solid var(--border-color)",

(the theme's tokens are ``--shadow-*`` and ``--border-primary``).  A declaration that uses an
undefined variable is *invalid at computed-value time*, so the browser throws away the whole
declaration: the toast had no border and no shadow (``getComputedStyle`` in Chromium: ``border: 0px
none``, ``box-shadow: none``).  Its fill is ``--bg-tertiary`` and the header of the page, which it
slides over from the top of the window, is the same family of colours, so on a phone the pill melted
into the header, text floating over the theme and settings buttons, with no edge to say it was a
layer (the same in both themes: the dark pill ``#30302e`` over the dark header, the light ``#f2f1ec``
over the light one).

The toast is fixed, and the tokens are defined: the tests below read the real inline style of the
toast out of ``app.js``, resolve it through the real stylesheet's tokens, and check that the border
and the shadow exist and can be seen.  The cause is a class of mistake, a ``var(--name)`` with no
definition and no fallback, so the second half scans every first-party stylesheet, script and
template for that class; the two above were the only ones.
"""

from __future__ import annotations

import json
import re
import subprocess
from pathlib import Path

import pytest

from tests.test_effective_colours_reach_aa_r992 import AA, THEMES, _env
from tests.test_white_on_orange_contrast_r979 import _over, _ratio, _resolve, _rgba

PACKAGE = Path(__file__).resolve().parents[1] / "src" / "ai_intervention_agent"
STATIC = PACKAGE / "static"
APP_JS = STATIC / "js" / "app.js"

# What is needed to see an edge that is not text (R1025 uses the same, 1.15:1).
FRAME_VISIBLE = 1.15
VENDOR_JS = {"marked.js", "prism.js", "tex-mml-chtml.js"}


def _toast_style() -> dict[str, str]:
    """The object ``_showToast`` assigns to the toast's ``style``, evaluated by node."""
    source = APP_JS.read_text(encoding="utf-8")
    start = source.index("Object.assign(toast.style, {")
    open_at = source.index("{", start)
    depth, end = 0, open_at
    for end in range(open_at, len(source)):
        depth += source[end] == "{"
        depth -= source[end] == "}"
        if depth == 0:
            break
    literal = source[open_at : end + 1]
    done = subprocess.run(
        ["node", "-e", f"console.log(JSON.stringify({literal}))"],
        capture_output=True,
        text=True,
        check=True,
    )
    return json.loads(done.stdout)


def _first_party_sources() -> list[Path]:
    css = [p for p in (STATIC / "css").glob("*.css") if ".min." not in p.name]
    js = [
        p
        for p in (STATIC / "js").glob("*.js")
        if ".min." not in p.name and p.name not in VENDOR_JS
    ]
    return sorted([*css, *js, *(PACKAGE / "templates").glob("*.html")])


def _tokens() -> tuple[set[str], dict[str, set[str]]]:
    """The custom properties the first-party files define, and where each ``var()`` without a
    fallback is used."""
    defined: set[str] = set()
    unguarded: dict[str, set[str]] = {}
    for path in _first_party_sources():
        text = path.read_text(encoding="utf-8", errors="replace")
        defined.update(re.findall(r"(--[\w-]+)\s*:", text))
        defined.update(re.findall(r"setProperty\(\s*['\"](--[\w-]+)['\"]", text))
        for name in re.findall(r"var\(\s*(--[\w-]+)\s*\)", text):
            unguarded.setdefault(name, set()).add(path.name)
    return defined, unguarded


def _colour_in(value: str, env: dict[str, str]) -> str | None:
    """The first colour of an inline style value, after the tokens are resolved."""
    match = re.search(r"rgba?\([^)]*\)|#[0-9a-fA-F]{3,8}\b", _resolve(value, env))
    return match.group(0) if match else None


class TestTheToastCanBeToldFromWhatLiesUnderIt:
    def test_it_uses_only_tokens_that_exist(self) -> None:
        defined, _unguarded = _tokens()
        used = set(re.findall(r"var\(\s*(--[\w-]+)", " ".join(_toast_style().values())))
        assert used, "the toast uses no token at all"
        assert used <= defined, f"undefined: {sorted(used - defined)}"

    @pytest.mark.parametrize("theme", THEMES)
    def test_it_has_a_border_that_can_be_seen(self, theme: str) -> None:
        env, style = _env(theme), _toast_style()
        width = re.match(r"\s*(\d+(?:\.\d+)?)px", style["border"])
        assert width and float(width.group(1)) >= 1, style["border"]
        colour = _colour_in(style["border"], env)
        assert colour, f"no colour in {style['border']!r} once the tokens are resolved"
        fill = _rgba(_resolve(style["background"], env))[:3]
        ratio = _ratio(_over(colour, fill), fill)
        assert ratio >= FRAME_VISIBLE, (
            f"the border is {ratio:.2f}:1 on the fill ({theme})"
        )

    @pytest.mark.parametrize("theme", THEMES)
    def test_it_casts_a_shadow(self, theme: str) -> None:
        env, style = _env(theme), _toast_style()
        shadow = _resolve(style["boxShadow"], env)
        assert shadow and shadow != "none", style["boxShadow"]
        colour = _colour_in(shadow, env)
        assert colour, (
            f"no colour in {style['boxShadow']!r} once the tokens are resolved"
        )
        assert _rgba(colour)[3] > 0, shadow
        blur = re.match(
            r"\s*-?\d+(?:\.\d+)?(?:px)?\s+-?\d+(?:\.\d+)?(?:px)?\s+(\d+)px", shadow
        )
        assert blur and int(blur.group(1)) > 0, f"no blur in {shadow!r}"

    @pytest.mark.parametrize("theme", THEMES)
    def test_control_its_text_reaches_aa(self, theme: str) -> None:
        env, style = _env(theme), _toast_style()
        fill = _rgba(_resolve(style["background"], env))[:3]
        ratio = _ratio(_over(_resolve(style["color"], env), fill), fill)
        assert ratio >= AA, f"the text is {ratio:.2f}:1 ({theme})"


class TestEveryTokenIsDefined:
    def test_control_the_scan_sees_the_tokens(self) -> None:
        defined, unguarded = _tokens()
        assert len(defined) >= 60, len(defined)
        assert len(unguarded) >= 30, len(unguarded)
        assert {"--bg-tertiary", "--border-primary", "--shadow-lg"} <= defined
        names = {path.name for path in _first_party_sources()}
        assert {"main.css", "app.js", "web_ui.html"} <= names, sorted(names)

    def test_nothing_uses_a_token_that_nobody_defines(self) -> None:
        defined, unguarded = _tokens()
        missing = {
            name: sorted(files)
            for name, files in unguarded.items()
            if name not in defined
        }
        assert not missing, missing
