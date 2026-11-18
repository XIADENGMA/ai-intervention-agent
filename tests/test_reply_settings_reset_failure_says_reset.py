"""A reply settings reset that fails says "reset", not "save".

``resetFeedbackConfig`` showed the text of a failed save ("Could not save the reply settings")
after a reset. A message from the server still wins over the default text.
"""

from __future__ import annotations

import json
import shutil
from typing import Any

import pytest

from tests.test_settings_manager_feedback_config_save_queue_r452 import (
    SETTINGS_MANAGER_JS,
    _run_node,
    _settings_manager_harness,
)

needs_node = pytest.mark.skipif(
    shutil.which("node") is None, reason="node runtime unavailable"
)

RESET_FAILED = {"message": "settings.feedbackConfigResetFailed", "kind": "error"}


@pytest.fixture(params=["source", "minified"])
def run_page(request: pytest.FixtureRequest) -> Any:
    """Runs a case against ``settings-manager.js`` and against its minified copy."""
    variant = (
        SETTINGS_MANAGER_JS
        if request.param == "source"
        else SETTINGS_MANAGER_JS.with_name("settings-manager.min.js")
    )

    def go(case_js: str) -> Any:
        script = _settings_manager_harness(case_js)
        assert repr(str(SETTINGS_MANAGER_JS)) in script
        script = script.replace(repr(str(SETTINGS_MANAGER_JS)), repr(str(variant)))
        return json.loads(_run_node(script))

    return go


@needs_node
class TestAFailedReset:
    def test_a_refusal_without_a_message_says_reset(self, run_page: Any) -> None:
        got = run_page(
            """
            const manager = new exported.SettingsManager();
            manager.feedbackConfig = { frontend_countdown: 60 };
            const reset = manager.resetFeedbackConfig();
            await sandbox.__flushMicrotasks(4);
            sandbox.__fetchCalls[0].resolve({ status: 'error' }, false);
            await reset;
            process.stdout.write(JSON.stringify({ statusCalls: sandbox.__statusCalls }));
            """
        )
        assert got["statusCalls"] == [RESET_FAILED]

    def test_a_request_that_fails_says_reset(self, run_page: Any) -> None:
        got = run_page(
            """
            const manager = new exported.SettingsManager();
            manager.feedbackConfig = { frontend_countdown: 60 };
            const reset = manager.resetFeedbackConfig();
            await sandbox.__flushMicrotasks(4);
            sandbox.__fetchCalls[0].reject(new Error('network down'));
            await reset;
            process.stdout.write(JSON.stringify({ statusCalls: sandbox.__statusCalls }));
            """
        )
        assert got["statusCalls"] == [RESET_FAILED]

    def test_the_message_of_the_server_wins(self, run_page: Any) -> None:
        got = run_page(
            """
            const manager = new exported.SettingsManager();
            manager.feedbackConfig = { frontend_countdown: 60 };
            const reset = manager.resetFeedbackConfig();
            await sandbox.__flushMicrotasks(4);
            sandbox.__fetchCalls[0].resolve({ status: 'error', message: 'refused' }, false);
            await reset;
            process.stdout.write(JSON.stringify({ statusCalls: sandbox.__statusCalls }));
            """
        )
        assert got["statusCalls"] == [{"message": "refused", "kind": "error"}]

    def test_the_text_exists_in_every_locale_and_differs_from_the_save_text(
        self,
    ) -> None:
        locales = SETTINGS_MANAGER_JS.parent.parent / "locales"
        for name in ("en", "zh-CN", "zh-TW"):
            settings = json.loads((locales / f"{name}.json").read_text("utf-8"))[
                "settings"
            ]
            assert settings["feedbackConfigResetFailed"], name
            assert (
                settings["feedbackConfigResetFailed"]
                != settings["feedbackConfigSaveFailed"]
            ), name
