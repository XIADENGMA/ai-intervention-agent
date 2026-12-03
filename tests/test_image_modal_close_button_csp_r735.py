"""Image preview close button works under CSP without inline handlers.

``script-src`` disallows ``'unsafe-inline'``, so ``onclick`` on the × never
runs.  ``_initImageModalOnce`` attaches the listener once and drops the attribute.

Tests run ``image-upload.js`` in Node with a bubbling DOM and lint the template.

After the cutover the Python product and the page scripts are gone. This file keeps the tests that read files that stay: the page template, the stylesheets, the locales, the guides and the VS Code panel.
"""

from __future__ import annotations

import re
from html.parser import HTMLParser
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[1]
TEMPLATE = REPO_ROOT / "src" / "ai_intervention_agent" / "templates" / "web_ui.html"


def _template_start_tags() -> list[tuple[str, dict[str, str | None]]]:
    """Every start tag of the real template as ``(tag, {attribute: value})``."""
    text = TEMPLATE.read_text(encoding="utf-8")
    text = re.sub(r"\{\{.*?\}\}", "PH", text, flags=re.DOTALL)
    text = re.sub(r"\{%.*?%\}", "", text, flags=re.DOTALL)

    class Collector(HTMLParser):
        def __init__(self) -> None:
            super().__init__(convert_charrefs=True)
            self.tags: list[tuple[str, dict[str, str | None]]] = []

        def handle_starttag(
            self, tag: str, attrs: list[tuple[str, str | None]]
        ) -> None:
            self.tags.append((tag, dict(attrs)))

        def handle_startendtag(
            self, tag: str, attrs: list[tuple[str, str | None]]
        ) -> None:
            self.tags.append((tag, dict(attrs)))

    collector = Collector()
    collector.feed(text)
    return collector.tags


def test_template_has_no_inline_event_handler_attributes() -> None:
    offenders = [
        f"<{tag} {name}=...>"
        for tag, attrs in _template_start_tags()
        for name in attrs
        if re.fullmatch(r"on[a-z]+", name)
    ]
    # ``script-src`` has no ``'unsafe-inline'``: such an attribute is dead code
    # that also logs a CSP violation on every page load.
    assert offenders == [], offenders


def test_template_close_button_is_a_labelled_button_inside_the_dialog() -> None:
    tags = _template_start_tags()
    dialog_index = next(
        index
        for index, (_tag, attrs) in enumerate(tags)
        if attrs.get("id") == "image-modal"
    )
    buttons = [
        attrs
        for _tag, attrs in tags[dialog_index + 1 :]
        if "image-modal-close" in (attrs.get("class") or "").split()
    ]
    assert len(buttons) == 1
    assert buttons[0].get("type") == "button"
    assert buttons[0].get("aria-label")
