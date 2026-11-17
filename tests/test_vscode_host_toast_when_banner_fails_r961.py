"""macOS 横幅未送达时，宿主须补发 VS Code toast 通知。

``presentation: auto`` 且 ``macos_native`` 失败、事件被降为 statusBar 时，
``_toastWhenTheBannerFailed`` 以 ``toast`` + ``:no-banner`` 去重键再 dispatch 一次。
行为由 ``host-notification-delivery.test.js`` 覆盖；本文件锁源码形状。
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[1]
WEBVIEW_TS = REPO_ROOT / "packages" / "vscode" / "webview.ts"
HOST_TEST = (
    REPO_ROOT / "packages" / "vscode" / "test" / "host-notification-delivery.test.js"
)
SUITE = "Host notification delivery when the banner fails"


def _method(source: str, name: str) -> str:
    head = re.search(rf"^  {re.escape(name)}\(", source, re.M)
    assert head is not None, name
    start = source.index("{", source.index(")", head.end()))
    depth = 0
    for index in range(start, len(source)):
        if source[index] == "{":
            depth += 1
        elif source[index] == "}":
            depth -= 1
            if depth == 0:
                return source[head.start() : index + 1]
    raise AssertionError(f"unterminated {name}")


class TestTheHostSource(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.source = WEBVIEW_TS.read_text(encoding="utf-8")
        cls.helper = _method(cls.source, "_toastWhenTheBannerFailed")
        cls.dispatch = _method(cls.source, "_dispatchNotificationEvent")

    def test_the_dispatcher_hands_every_result_to_the_helper(self) -> None:
        dispatch = self.dispatch
        sent = dispatch.index("this._notificationCenter.dispatch(event)")
        handed = dispatch.index(
            "this._toastWhenTheBannerFailed(rawEvent, event, result);"
        )
        self.assertLess(sent, handed)
        self.assertEqual(dispatch.count("_toastWhenTheBannerFailed"), 1)

    def test_only_an_auto_event_that_became_the_status_bar_message_qualifies(
        self,
    ) -> None:
        helper = self.helper
        self.assertIn('rawMd.presentation !== "auto") return;', helper)
        self.assertIn('md.presentation !== "statusBar") return;', helper)

    def test_only_a_banner_that_was_tried_and_failed_qualifies(self) -> None:
        helper = self.helper
        self.assertIn("result.skipped", helper)
        self.assertIn(
            "result.delivered[NotificationType.MACOS_NATIVE] !== false) return;",
            helper,
        )

    def test_the_second_notification_is_a_toast_in_the_editor_only(self) -> None:
        helper = self.helper
        self.assertIn("types: [NotificationType.VSCODE],", helper)
        self.assertIn('metadata: { ...md, presentation: "toast" },', helper)
        self.assertIn("delete toast.id;", helper)
        self.assertIn('toast.dedupeKey = event.dedupeKey + ":no-banner";', helper)
        self.assertIn("this._notificationCenter.dispatch(toast)", helper)

    def test_the_helper_cannot_throw_into_the_dispatcher(self) -> None:
        helper = self.helper
        self.assertIn("): void {\n    try {\n", helper)
        self.assertIn(".catch(() => {})", helper)


class TestTheHostSuite(unittest.TestCase):
    def test_the_extension_host_suite_covers_the_cases(self) -> None:
        text = HOST_TEST.read_text(encoding="utf-8")
        self.assertIn(f"suite('{SUITE}'", text)
        block = text.split(f"suite('{SUITE}'", 1)[1].split("\nsuite(", 1)[0]
        names = re.findall(r"^  test\('([^']+)'", block, re.M)
        self.assertEqual(
            names,
            [
                "a banner that could not be shown: the notification comes again as a toast",
                "a banner that was shown: nothing more (control)",
                "a dispatch that was skipped (a duplicate) raises nothing more",
                "an event that asked for the status bar itself stays there when the banner fails",
                "the test button goes the same way: a failed banner gives the toast",
                "through the real centre and providers: status-bar message, then the toast, once per task",
            ],
        )


if __name__ == "__main__":
    unittest.main()
