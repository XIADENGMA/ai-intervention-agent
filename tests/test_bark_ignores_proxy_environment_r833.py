"""Docs and code agree: Bark push ignores HTTP proxy environment variables.

``BarkNotificationProvider`` uses ``trust_env=False``, so pushes go to ``bark_url`` even when
``HTTP_PROXY`` / ``HTTPS_PROXY`` / ``ALL_PROXY`` (any case) or the OS proxy is set.
``NotificationConfig`` has no proxy field. On proxy-only networks, terminal ``curl`` to Bark can
work while the app push does not, which looks like a silent failure.

This file checks: (1) a live provider hits a loopback Bark server and never the stand-in proxy,
with ``trust_env=False`` on the client; a default ``httpx`` client with the same env still uses the
proxy as a control. (2) No proxy knob in notification settings. (3) English and zh-CN docs name the
variables, ``bark_url``, the symptom, and cross-link configuration and troubleshooting.

After the cutover the Python product and the page scripts are gone. This file keeps the tests that read files that stay: the page template, the stylesheets, the locales, the guides and the VS Code panel.
"""

from __future__ import annotations

import re
from pathlib import Path
from typing import NamedTuple

import pytest

REPO = Path(__file__).resolve().parent.parent
DOCS = REPO / "docs"


# --------------------------------------------------------------------------------------
# C. The documentation
# --------------------------------------------------------------------------------------


class Docs(NamedTuple):
    troubleshooting: Path
    configuration: Path
    does_not_read: str  # how the language says "does not read"


LANGUAGES = {
    "en": Docs(DOCS / "troubleshooting.md", DOCS / "configuration.md", "does not read"),
    "zh-CN": Docs(
        DOCS / "troubleshooting.zh-CN.md", DOCS / "configuration.zh-CN.md", "不读"
    ),
}
SECTION = (
    r"^## 4\. "  # "No notifications arrive": the table of channels, Bark's row included
)
NEXT_SECTION = r"^## 5\. "
TABLE_END = (
    "| `bark_timeout`"  # the last row of the notification table of the reference
)

VARIABLES = ("HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY")


def _troubleshooting_section(language: str) -> str:
    text = LANGUAGES[language].troubleshooting.read_text(encoding="utf-8")
    start = re.search(SECTION, text, re.M)
    end = re.search(NEXT_SECTION, text, re.M)
    assert start and end and start.start() < end.start()
    return text[start.start() : end.start()]


def _the_proxy_paragraph(language: str) -> str:
    """The one paragraph of the section that is about proxy variables (the section's table names
    ``bark_url`` and the check with ``curl`` by itself, so the section as a whole proves nothing)."""
    paragraphs = [
        paragraph
        for paragraph in _troubleshooting_section(language).split("\n\n")
        if "_PROXY" in paragraph
    ]
    assert len(paragraphs) == 1, paragraphs
    return paragraphs[0]


def _paragraph_after_the_notification_table(language: str) -> str:
    text = LANGUAGES[language].configuration.read_text(encoding="utf-8")
    after = text[text.index(TABLE_END) :]
    # the table's last row ends at the first blank line; the paragraph runs to the next one
    _, _, rest = after.partition("\n\n")
    paragraph, _, _ = rest.partition("\n\n")
    assert paragraph.strip(), "nothing follows the notification table"
    assert not paragraph.lstrip().startswith("#"), (
        "the notification table is followed by a heading, not by the note"
    )
    return paragraph


def _slug(heading: str) -> str:
    """The anchor GitHub gives a heading: lower-case, punctuation dropped, blanks to hyphens."""
    text = heading.lstrip("#").strip().lower()
    text = re.sub(r"[^\w\s-]", "", text, flags=re.UNICODE)
    return re.sub(r"\s", "-", text)


@pytest.mark.parametrize("language", LANGUAGES)
class TestTheDocumentationSaysSo:
    def test_the_troubleshooting_section_names_the_variables_and_the_setting(
        self, language: str
    ) -> None:
        paragraph = _the_proxy_paragraph(language)
        for name in (*VARIABLES, "bark_url"):
            assert name in paragraph, name
        assert LANGUAGES[language].does_not_read in paragraph

    def test_the_troubleshooting_section_tells_the_symptom(self, language: str) -> None:
        # the check the table already recommends, which works where the push does not
        assert 'curl -v "$BARK_URL/$DEVICE_KEY/test"' in _the_proxy_paragraph(language)

    def test_the_configuration_reference_says_it_under_the_table(
        self, language: str
    ) -> None:
        paragraph = _paragraph_after_the_notification_table(language)
        for name in (*VARIABLES, "bark_url"):
            assert name in paragraph, name
        assert LANGUAGES[language].does_not_read in paragraph

    def test_the_link_leads_to_the_section(self, language: str) -> None:
        paragraph = _paragraph_after_the_notification_table(language)
        match = re.search(r"\]\((troubleshooting[^)#]*\.md)#([^)]+)\)", paragraph)
        assert match, paragraph
        target = DOCS / match.group(1)
        assert target == LANGUAGES[language].troubleshooting
        headings = [
            line
            for line in target.read_text(encoding="utf-8").splitlines()
            if re.match(SECTION, line)
        ]
        assert len(headings) == 1
        assert match.group(2) == _slug(headings[0])
