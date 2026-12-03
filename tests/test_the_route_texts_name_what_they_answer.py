"""Three texts of the Web UI say what the routes and the page really do.

* ``GET /api/config``: a task that holds no options gives ``[]`` when it came from
  ``interactive_feedback`` or from a ``POST /api/tasks`` with an empty array. It gives ``null``
  only when ``POST /api/tasks`` left the field out. No task gives ``[]``. The Swagger text said
  ``null`` for every task without options.
* ``POST /api/update-language``: ``500`` is an unexpected error while the config is updated. A
  write that fails later, in the background thread, never reaches the answer. The Swagger text
  called the ``500`` "writing the config failed".
* The page says "Could not load the question" when ``/api/config`` fails. It said "settings",
  which the page only has behind the gear button.

The Rust cutover removed the Python code that this file tested. Only the locale text check stays. The record is docs/rust-rewrite/cutover/tests-done-b.tsv.
"""

from __future__ import annotations

import json
import re
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
STATIC = REPO_ROOT / "src" / "ai_intervention_agent" / "static"


class TestThePageSaysWhatItCouldNotLoad:
    def test_no_language_blames_the_settings(self) -> None:
        expected = {
            "en": "Could not load the question. Refresh the page.",
            "zh-CN": "没能加载提问，请刷新页面",
            "zh-TW": "沒能載入提問，請重新整理頁面",
        }
        for lang, text in expected.items():
            path = STATIC / "locales" / f"{lang}.json"
            assert json.loads(path.read_text("utf-8"))["status"]["loadFailed"] == text
        assert not re.search(
            r"settings|设置|設定",
            " ".join(expected.values()),
        )
