"""A reply settings reset that fails says "reset", not "save".

``resetFeedbackConfig`` showed the text of a failed save ("Could not save the reply settings")
after a reset. A message from the server still wins over the default text.

The Rust cutover removed the Python code that this file tested. Only the locale text check stays. The record is docs/rust-rewrite/cutover/tests-done-b.tsv.
"""

from __future__ import annotations

import json
from pathlib import Path

LOCALES = (
    Path(__file__).resolve().parent.parent
    / "src"
    / "ai_intervention_agent"
    / "static"
    / "locales"
)


class TestAFailedReset:
    def test_the_text_exists_in_every_locale_and_differs_from_the_save_text(
        self,
    ) -> None:
        for name in ("en", "zh-CN", "zh-TW"):
            settings = json.loads((LOCALES / f"{name}.json").read_text("utf-8"))[
                "settings"
            ]
            assert settings["feedbackConfigResetFailed"], name
            assert (
                settings["feedbackConfigResetFailed"]
                != settings["feedbackConfigSaveFailed"]
            ), name
