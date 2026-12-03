"""The hairline that belongs to the options block must follow the block.

The Web UI keeps one page for every task. Between ``#content-container`` and
the textarea sit two elements that only make sense together:

* ``#options-container`` - the checkboxes of ``predefined_options``;
* ``#separator`` - the 0.5px rule with ``1.25rem`` margins above and below that
  divides the options from the text box.

Both start as ``class="hidden"`` in ``web_ui.html``.  ``updateOptionsDisplay``
(``multi_task.js``, the single source of truth for this region)
shows them for a task that has options.  For a task *without* options it hid
only the container: ``#separator`` kept the ``visible`` class of the previous
task, so the same prompt looked different depending on what had been on the
page before - a stray hairline and 20.5 px of extra space above the text box
(real Chrome, same options-less task: the textarea started at y=315.5 after a
switch from a task with options and at y=295 on a fresh load).  A tab that
stays open for a whole working day goes through exactly this sequence every
time an agent asks a question with options and the next one without.

The contract tested here is "history independence" for the region: after any
sequence of calls, the separator is shown if and only if the options block is
shown, and a task without options leaves the region exactly as a fresh page
has it.  The Node tests drive the real ``updateOptionsDisplay`` against a DOM
whose ``hidden`` / ``visible`` classes are resolved the way ``main.css``
resolves them (anchored by the stylesheet tests below).

The Rust cutover removed the Python code that this file tested. The tests that ran the removed page script in Node are gone. The checks of the stylesheet and the template stay. The record is docs/rust-rewrite/cutover/tests-done-b.tsv.
"""

from __future__ import annotations

import re
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
PACKAGE = REPO_ROOT / "src" / "ai_intervention_agent"
MAIN_CSS = PACKAGE / "static" / "css" / "main.css"
TEMPLATE = PACKAGE / "templates" / "web_ui.html"


def _rule_declarations(css: str, selector: str) -> str:
    match = re.search(rf"(?m)^{re.escape(selector)}\s*\{{([^}}]*)\}}", css)
    assert match is not None, f"{selector} rule not found in main.css"
    return match.group(1)


class TestTheStateModelIsTheStylesheet:
    """The cascade model of the Node tests is only as good as these anchors."""

    def test_hidden_and_visible_are_equal_specificity_important_rules(self) -> None:
        css = MAIN_CSS.read_text(encoding="utf-8")
        hidden = _rule_declarations(css, ".hidden")
        visible = _rule_declarations(css, ".visible")
        assert re.search(r"display\s*:\s*none\s*!important", hidden)
        assert re.search(r"display\s*:\s*block\s*!important", visible)

    def test_visible_is_declared_after_hidden(self) -> None:
        # Both are single-class selectors and both are !important, so for an
        # element that carries both classes the later rule wins: ``visible``.
        css = MAIN_CSS.read_text(encoding="utf-8")
        hidden_at = re.search(r"(?m)^\.hidden\s*\{", css)
        visible_at = re.search(r"(?m)^\.visible\s*\{", css)
        assert hidden_at is not None and visible_at is not None
        assert hidden_at.start() < visible_at.start()

    def test_the_page_starts_with_both_elements_hidden(self) -> None:
        template = TEMPLATE.read_text(encoding="utf-8")
        for element_id in ("options-container", "separator"):
            match = re.search(
                rf'<div\s+class="([^"]*)"\s+id="{element_id}"', template, re.S
            )
            assert match is not None, f"#{element_id} missing from web_ui.html"
            assert "hidden" in match.group(1).split(), (
                f"#{element_id} must start hidden: {match.group(1)!r}"
            )
