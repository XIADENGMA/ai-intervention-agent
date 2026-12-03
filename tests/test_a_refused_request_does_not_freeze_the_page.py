"""A page that is told "no" keeps showing what it knows only when it cannot do better.

Two answers of the Web UI used to leave the open page as it was, with nothing that would change it:

* ``401`` on the task list. On a Web UI that listens beyond this computer, the sign-in of a browser
  ends when ``network_security.api_token`` is changed (the server says so: "the sign-in of every
  browser ends at once"). The page went on showing its last question; its stream could not
  reconnect and said "reconnecting" for good; only a reload by hand brought the sign-in form.
  The page now reloads itself, once, when no text or image that the reviewer added would go with it,
  and says what happened when something would.
* ``404`` / ``409`` on a submit. The question on screen is no longer open (it was answered in
  another window, or it is gone after a restart). The page said so and went on offering the question
  until the next poll, up to 30 seconds with the stream up. It now reads the task list at once.

The real ``app.js`` and ``multi_task.js`` run in the Node ``vm`` of
``test_closed_card_goes_away_when_the_service_is_back`` (small DOM, fake clock, scripted ``fetch``).

After the cutover the Python product and the page scripts are gone. This file keeps the tests that read files that stay: the page template, the stylesheets, the locales, the guides and the VS Code panel.
"""

from __future__ import annotations

import json
import unittest

from tests.test_closed_card_goes_away_when_the_service_is_back import APP_JS, REPO_ROOT

LOCALES = APP_JS.parent.parent / "locales"


DOCS = REPO_ROOT / "docs"


def _flat(name: str) -> str:
    return " ".join((DOCS / name).read_text(encoding="utf-8").split())


def _squeezed(name: str) -> str:
    """A line break inside a Chinese sentence is not a space: the guide may break anywhere."""
    return "".join((DOCS / name).read_text(encoding="utf-8").split())


class TestTheGuidesSayWhatThePageDoes(unittest.TestCase):
    def test_the_guides_say_that_text_is_kept_and_what_the_page_says(self) -> None:
        english = json.loads((LOCALES / "en.json").read_text(encoding="utf-8"))
        self.assertIn("sign-in has ended", english["status"]["signInEnded"])
        for name in ("configuration.md", "troubleshooting.md"):
            self.assertIn("says that the sign-in has ended", _flat(name), name)
            self.assertIn("text or an image of yours", _flat(name), name)
        for name in ("configuration.zh-CN.md", "troubleshooting.zh-CN.md"):
            self.assertIn("提示登录已失效", _squeezed(name), name)
            self.assertIn("文字或图片", _squeezed(name), name)


if __name__ == "__main__":
    unittest.main()
