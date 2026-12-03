"""OpenAPI success schemas must match live JSON from Web UI routes.

Sweep ``/api/`` routes in three queue states and validate responses against each docstring schema.
Eight fields must be ``nullable: true`` when the API returns null; ``POST /api/update-language`` is documented.

The Rust cutover removed the Python code that this file tested. Only the check that the troubleshooting guides name the keys stays. The record is docs/rust-rewrite/cutover/tests-done-b.tsv.
"""

from __future__ import annotations

from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parent.parent
DOCS = ROOT / "docs"


class TestTheTroubleshootingExamplesAreTrue:
    """Section 13 of the troubleshooting guides describes the output of two ``curl | jq`` lines.
    The first showed ``jq '.entries | length'`` (which works) and said it returned ``null``
    because the consumer "was reading ``.logs``" (``jq '.logs | length'`` prints ``0``, not
    ``null``); the second said a field ``status`` had been renamed, but the notification check
    has never had one, it answers with ``ok``.  The lines now show the wrong key and what it
    really prints, and the endpoints still answer that way."""

    @pytest.mark.parametrize(
        ("name", "logs_sentence", "check_sentence"),
        [
            (
                "troubleshooting.md",
                "list is under `.entries`",
                "answers with `ok`, not `status`",
            ),
            (
                "troubleshooting.zh-CN.md",
                "列表在 `.entries` 下面",
                "检查结果叫 `ok`，不叫 `status`",
            ),
        ],
        ids=["en", "zh-CN"],
    )
    def test_the_guides_name_those_keys(
        self, name: str, logs_sentence: str, check_sentence: str
    ) -> None:
        text = (DOCS / name).read_text(encoding="utf-8")
        assert "jq '.logs'" in text
        assert logs_sentence in text
        assert "jq '.checks.notification.status'" in text
        assert check_sentence in text
