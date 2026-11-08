"""R1069 — choosing a language says "not written to the file" when the server could not write it.

Why this exists
---------------
R1065 made three config routes (``/api/update-notification-config``, ``/api/update-feedback-config``,
``/api/reset-feedback-config``) answer ``"persisted": false`` while the server's ``config.toml``
cannot be parsed: the change is in force in the running process, every write is skipped so that the
person's file is never overwritten with defaults (R783), and the page used to say "saved".

The language menu of the page is the fourth thing that writes to that file.  ``POST
/api/update-language`` answered ``200 {"status": "success", "language": ...}`` whatever the state of
the file, and the page never looks at the answer except for a status code it logs with
``console.warn``.  The page is in the new language at once; after a restart of the server it is in
the old one again, and nothing said why.

Decision 71A (the person who owns the page): the route carries ``"persisted": false`` in the same
state, and the page says, in the same words as for the other settings (``settings.configNotPersisted``:
"Applied, but not written to the config file: it cannot be parsed. Fix the file, then save again."),
that the choice is only in the running server.  Decision 72A: ``POST /api/system/ios-a2hs-dismiss``
(the memory of "do not show the add-to-home-screen hint again") stays as it is: a hint that comes back
once more is no loss worth a message.  The VS Code panel has no language menu (it follows the window
and the server) and posts nothing to this route, so it has nothing to change.

* the answer is exactly what it was, plus the field in that one state: the field is only ever sent
  as ``false``, so nothing that reads the answer today can break;
* the language is still carried out in the running process; only the file is left alone;
* an answer in which nothing was chosen (a language the route refuses with 400, a body that is not a
  JSON object) does not carry it;
* the judgement is made in one place (``persistence_note``), so the four routes cannot disagree about
  when a change counts as "not written";
* the page says it once, after the last answer of a run of selections; an answer without the field
  (every answer of an older server), one that cannot be read, and a request that failed (which has
  only ever been logged) stay silent.

Pattern: B (Flask test client) with a real ``ConfigManager`` on a throw-away file for the route, C
(runtime) for the page — the real ``settings-manager.js`` (and its minified copy) in a Node ``vm``
with a scripted ``fetch`` — and one test that feeds the answer of the real route to the real page.
"""

from __future__ import annotations

import ast
import json
import shutil
import textwrap
import tomllib
from collections.abc import Iterator
from pathlib import Path
from typing import Any
from unittest.mock import MagicMock, patch

import pytest
import yaml
from flask.testing import FlaskClient

from ai_intervention_agent.config_manager import ConfigManager
from ai_intervention_agent.web_ui import WebFeedbackUI
from tests.test_settings_manager_feedback_config_save_queue_r452 import (
    SETTINGS_MANAGER_JS,
    _run_node,
    _settings_manager_harness,
)

needs_node = pytest.mark.skipif(
    shutil.which("node") is None, reason="node runtime unavailable"
)

WEB_UI = "ai_intervention_agent.web_ui"
URL = "/api/update-language"
LANGUAGES = ["auto", "en", "zh-CN", "zh-TW"]

VALID = (
    b"[web_ui]\nport = 18792\nlanguage = 'auto'\n\n[notification]\nsound_volume = 80\n"
)
BROKEN = {
    "line-that-is-no-toml": (
        b"[web_ui]\nport = 18792\nthis is not valid toml\n\n[notification]\nsound_volume = 80\n"
    ),
    "same-key-twice": b"[web_ui]\nport = 18792\nport = 18793\n",
    "binary-garbage": bytes(range(256)) * 4,
}

NOT_WRITTEN = {"message": "settings.configNotPersisted", "kind": "error"}


@pytest.fixture(scope="module")
def client() -> FlaskClient:
    ui = WebFeedbackUI(
        prompt="r1069", task_id="r1069-task", auto_resubmit_timeout=0, port=19969
    )
    ui.app.config["TESTING"] = True
    ui.limiter.enabled = False
    return ui.app.test_client()


@pytest.fixture
def open_manager(tmp_path: Path) -> Iterator[Any]:
    """``open(content)`` -> a real manager on a file with that content; all are shut down."""
    managers: list[ConfigManager] = []

    def open_(content: bytes) -> tuple[ConfigManager, Path]:
        path = tmp_path / f"config-{len(managers)}.toml"
        path.write_bytes(content)
        manager = ConfigManager(str(path))
        managers.append(manager)
        return manager, path

    yield open_
    for manager in managers:
        manager.shutdown()


def _post(client: FlaskClient, manager: Any, body: Any) -> Any:
    with patch(f"{WEB_UI}.get_config", return_value=manager):
        return client.post(URL, json=body)


# ---------------------------------------------------------------------------
# The route
# ---------------------------------------------------------------------------
class TestTheRouteSaysThatNothingWasWritten:
    @pytest.mark.parametrize("kind", sorted(BROKEN))
    @pytest.mark.parametrize("language", LANGUAGES)
    def test_the_answer_carries_persisted_false(
        self, client: FlaskClient, open_manager: Any, kind: str, language: str
    ) -> None:
        manager, path = open_manager(BROKEN[kind])
        resp = _post(client, manager, {"language": language})
        assert resp.status_code == 200, resp.get_data(as_text=True)
        assert resp.get_json() == {
            "status": "success",
            "language": language,
            "persisted": False,
        }

        # What a save does now: nothing, and the file is the person's own.
        before = path.read_bytes()
        manager.force_save()
        assert path.read_bytes() == before

    @pytest.mark.parametrize("language", LANGUAGES)
    def test_the_language_is_carried_out_in_the_running_process(
        self, client: FlaskClient, open_manager: Any, language: str
    ) -> None:
        manager, _ = open_manager(BROKEN["line-that-is-no-toml"])
        manager.update_section("web_ui", {"language": "a-value-the-test-replaces"})
        assert manager.get_section("web_ui")["language"] == "a-value-the-test-replaces"
        resp = _post(client, manager, {"language": language})
        assert resp.status_code == 200
        assert manager.get_section("web_ui")["language"] == language

    @pytest.mark.parametrize("language", LANGUAGES)
    def test_control_a_good_file_gets_the_answer_it_always_got_and_the_change(
        self, client: FlaskClient, open_manager: Any, language: str
    ) -> None:
        manager, path = open_manager(VALID)
        resp = _post(client, manager, {"language": language})
        assert resp.status_code == 200, resp.get_data(as_text=True)
        assert resp.get_json() == {"status": "success", "language": language}

        # The absence of the field is true: the change is in the file once the writer has run.
        manager.force_save()
        written = tomllib.loads(path.read_text(encoding="utf-8"))
        assert written["web_ui"]["language"] == language

    def test_fixing_the_file_takes_the_field_away_again(
        self, client: FlaskClient, open_manager: Any
    ) -> None:
        manager, path = open_manager(BROKEN["line-that-is-no-toml"])
        assert (
            _post(client, manager, {"language": "en"}).get_json()["persisted"] is False
        )
        path.write_bytes(VALID)
        manager.reload()
        resp = _post(client, manager, {"language": "zh-CN"})
        assert resp.get_json() == {"status": "success", "language": "zh-CN"}

    def test_a_body_without_a_language_is_auto_and_says_so_too(
        self, client: FlaskClient, open_manager: Any
    ) -> None:
        manager, _ = open_manager(BROKEN["line-that-is-no-toml"])
        resp = _post(client, manager, {})
        assert resp.status_code == 200
        assert resp.get_json() == {
            "status": "success",
            "language": "auto",
            "persisted": False,
        }


class TestAnAnswerWithoutAChoiceHasNothingToSay:
    @pytest.mark.parametrize("language", ["fr", "", "zh-cn", "EN", "zh_CN"])
    def test_a_language_the_route_refuses(
        self, client: FlaskClient, open_manager: Any, language: str
    ) -> None:
        manager, _ = open_manager(BROKEN["line-that-is-no-toml"])
        before = manager.get_section("web_ui").get("language")
        resp = _post(client, manager, {"language": language})
        assert resp.status_code == 400
        assert "persisted" not in resp.get_json()
        assert manager.get_section("web_ui").get("language") == before

    @pytest.mark.parametrize("body", ["a string", 12, [1, 2], None])
    def test_a_body_that_is_not_an_object(
        self, client: FlaskClient, open_manager: Any, body: Any
    ) -> None:
        manager, _ = open_manager(BROKEN["line-that-is-no-toml"])
        resp = _post(client, manager, body)
        assert resp.status_code == 400
        assert "persisted" not in resp.get_json()


class TestOnlyARealTrueCounts:
    """Tests swap the manager for a ``MagicMock``, whose every attribute is truthy: not a verdict."""

    def test_a_magicmock_manager_gets_the_plain_answer(
        self, client: FlaskClient
    ) -> None:
        resp = _post(client, MagicMock(), {"language": "en"})
        assert resp.status_code == 200
        assert resp.get_json() == {"status": "success", "language": "en"}

    def test_a_manager_that_fails_is_a_failure_not_a_note(
        self, client: FlaskClient
    ) -> None:
        manager = MagicMock()
        manager.update_section.side_effect = RuntimeError("disk on fire")
        resp = _post(client, manager, {"language": "en"})
        assert resp.status_code == 500
        payload = resp.get_json()
        assert payload["status"] == "error"
        assert "persisted" not in payload


class TestTheLogTellsTheSameStory:
    def test_a_warning_when_the_file_cannot_take_the_language(
        self, client: FlaskClient, open_manager: Any
    ) -> None:
        manager, _ = open_manager(BROKEN["line-that-is-no-toml"])
        # The route logger is an EnhancedLogger (no propagation to the root): look at its calls.
        with patch(f"{WEB_UI}.logger") as log:
            _post(client, manager, {"language": "en"})
        warnings = [call.args[0] for call in log.warning.call_args_list]
        assert any("界面语言只在内存里更新了" in line for line in warnings), warnings

    def test_control_a_good_file_logs_no_such_warning(
        self, client: FlaskClient, open_manager: Any
    ) -> None:
        manager, _ = open_manager(VALID)
        with patch(f"{WEB_UI}.logger") as log:
            _post(client, manager, {"language": "en"})
        warnings = [call.args[0] for call in log.warning.call_args_list]
        assert not any("只在内存里" in line for line in warnings), warnings


class TestTheJudgementIsMadeInOnePlace:
    def test_the_notification_routes_and_the_language_route_share_the_function(
        self,
    ) -> None:
        from ai_intervention_agent import web_ui
        from ai_intervention_agent.web_ui_routes import (
            _config_persistence,
            notification,
        )

        assert web_ui.persistence_note is _config_persistence.persistence_note
        assert notification.persistence_note is _config_persistence.persistence_note

    def test_no_other_module_reads_the_flag_itself(self) -> None:
        """The flag is read by ``persistence_note`` (and defined by the manager), nowhere else."""
        root = Path(__file__).resolve().parent.parent / "src" / "ai_intervention_agent"
        allowed = {"_config_persistence.py", "config_manager.py"}
        offenders: list[str] = []
        for path in sorted(root.rglob("*.py")):
            if path.name in allowed:
                continue
            for node in ast.walk(ast.parse(path.read_text(encoding="utf-8"))):
                reads_the_attribute = (
                    isinstance(node, ast.Attribute)
                    and node.attr == "on_disk_config_invalid"
                )
                names_it = (
                    isinstance(node, ast.Constant)
                    and node.value == "on_disk_config_invalid"
                )
                if reads_the_attribute or names_it:
                    offenders.append(f"{path.relative_to(root)}:{node.lineno}")
        assert offenders == []


class TestTheDocumentationOfTheRoute:
    def test_the_swagger_text_describes_the_field(self, client: FlaskClient) -> None:
        view = client.application.view_functions["update_language"]
        doc = textwrap.dedent((view.__doc__ or "").split("---", 1)[1])
        spec = yaml.safe_load(doc)
        properties = spec["responses"][200]["schema"]["properties"]
        assert properties["persisted"]["type"] == "boolean"
        assert properties["persisted"]["enum"] == [False]
        assert properties["persisted"]["description"].strip()
        assert properties["status"]["enum"] == ["success"]
        assert properties["language"]["type"] == "string"


# ---------------------------------------------------------------------------
# The page
# ---------------------------------------------------------------------------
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


# A page, a way to choose a language the way the menu does, and a wait until the save queue is empty.
_PAGE = """
const manager = new exported.SettingsManager();
const choose = async (language) => {
  await manager._handleLanguageSelectChange(language);
};
const drained = async () => {
  while (manager._languagePersistPromise) {
    await manager._languagePersistPromise;
  }
};
"""


@needs_node
class TestThePageSaysSoAfterAChoice:
    def test_persisted_false_says_it_once(self, run_page: Any) -> None:
        got = run_page(
            _PAGE
            + """
            await choose('en');
            const urls = sandbox.__fetchCalls.map((call) => call.url);
            const bodies = sandbox.__fetchCalls.map((call) => call.body);
            sandbox.__fetchCalls[0].resolve({
              status: 'success', language: 'en', persisted: false,
            });
            await drained();
            process.stdout.write(JSON.stringify({
              urls, bodies, statusCalls: sandbox.__statusCalls,
              held: sandbox.window.AIIA_CONFIG_LANG,
            }));
            """
        )
        assert got["urls"] == [URL]
        assert got["bodies"] == [{"language": "en"}]
        assert got["statusCalls"] == [NOT_WRITTEN]
        # The page keeps the choice whatever the file did (R1018).
        assert got["held"] == "en"

    def test_nothing_is_said_before_the_answer(self, run_page: Any) -> None:
        got = run_page(
            _PAGE
            + """
            await choose('zh-CN');
            const before = sandbox.__statusCalls.length;
            sandbox.__fetchCalls[0].resolve({ status: 'success', persisted: false });
            await drained();
            process.stdout.write(JSON.stringify({
              before, after: sandbox.__statusCalls.length,
            }));
            """
        )
        assert got == {"before": 0, "after": 1}

    @pytest.mark.parametrize(
        "answer",
        [
            "{ status: 'success', language: 'en' }",
            "{ status: 'success', language: 'en', persisted: true }",
            "{ status: 'success', language: 'en', persisted: null }",
            "{ status: 'success', language: 'en', persisted: 0 }",
            "{ status: 'success', language: 'en', persisted: 'false' }",
            "{}",
            "null",
        ],
    )
    def test_only_a_false_counts(self, run_page: Any, answer: str) -> None:
        got = run_page(
            _PAGE
            + f"""
            await choose('en');
            sandbox.__fetchCalls[0].resolve({answer});
            await drained();
            process.stdout.write(JSON.stringify({{ statusCalls: sandbox.__statusCalls }}));
            """
        )
        assert got["statusCalls"] == []

    def test_an_answer_that_cannot_be_read_is_a_normal_answer(
        self, run_page: Any
    ) -> None:
        got = run_page(
            _PAGE
            + """
            sandbox.fetch = () => Promise.resolve({
              ok: true, status: 200, json: () => Promise.reject(new Error('not json')),
            });
            await choose('en');
            await drained();
            process.stdout.write(JSON.stringify({ statusCalls: sandbox.__statusCalls }));
            """
        )
        assert got["statusCalls"] == []

    def test_an_answer_object_without_a_json_method_is_a_normal_answer(
        self, run_page: Any
    ) -> None:
        got = run_page(
            _PAGE
            + """
            sandbox.fetch = () => Promise.resolve({ ok: true, status: 200 });
            await choose('en');
            await drained();
            process.stdout.write(JSON.stringify({ statusCalls: sandbox.__statusCalls }));
            """
        )
        assert got["statusCalls"] == []

    def test_a_refused_request_stays_as_quiet_as_it_was(self, run_page: Any) -> None:
        got = run_page(
            _PAGE
            + """
            await choose('en');
            sandbox.__fetchCalls[0].resolve({ status: 'error', message: 'no' }, false);
            await drained();
            process.stdout.write(JSON.stringify({ statusCalls: sandbox.__statusCalls }));
            """
        )
        assert got["statusCalls"] == []

    def test_a_request_that_never_arrived_stays_as_quiet_as_it_was(
        self, run_page: Any
    ) -> None:
        got = run_page(
            _PAGE
            + """
            await choose('en');
            sandbox.__fetchCalls[0].reject(new Error('network down'));
            await drained();
            process.stdout.write(JSON.stringify({ statusCalls: sandbox.__statusCalls }));
            """
        )
        assert got["statusCalls"] == []

    def test_two_choices_in_a_row_say_it_once_for_the_last_answer(
        self, run_page: Any
    ) -> None:
        got = run_page(
            _PAGE
            + """
            await choose('en');
            await choose('zh-CN');            // queued behind the request in flight
            sandbox.__fetchCalls[0].resolve({ status: 'success', persisted: false });
            await sandbox.__flushMicrotasks(10);
            const afterFirst = sandbox.__statusCalls.length;
            sandbox.__fetchCalls[1].resolve({ status: 'success', persisted: false });
            await drained();
            process.stdout.write(JSON.stringify({
              bodies: sandbox.__fetchCalls.map((call) => call.body),
              afterFirst,
              statusCalls: sandbox.__statusCalls,
            }));
            """
        )
        assert got["bodies"] == [{"language": "en"}, {"language": "zh-CN"}]
        assert got["afterFirst"] == 0
        assert got["statusCalls"] == [NOT_WRITTEN]

    def test_the_file_fixed_between_two_choices_leaves_nothing_to_say(
        self, run_page: Any
    ) -> None:
        got = run_page(
            _PAGE
            + """
            await choose('en');
            await choose('zh-CN');
            sandbox.__fetchCalls[0].resolve({ status: 'success', persisted: false });
            await sandbox.__flushMicrotasks(10);
            sandbox.__fetchCalls[1].resolve({ status: 'success' });
            await drained();
            process.stdout.write(JSON.stringify({ statusCalls: sandbox.__statusCalls }));
            """
        )
        assert got["statusCalls"] == []

    def test_a_later_choice_that_failed_does_not_repeat_the_old_note(
        self, run_page: Any
    ) -> None:
        got = run_page(
            _PAGE
            + """
            await choose('en');
            await choose('zh-CN');
            sandbox.__fetchCalls[0].resolve({ status: 'success', persisted: false });
            await sandbox.__flushMicrotasks(10);
            sandbox.__fetchCalls[1].resolve({ status: 'error' }, false);
            await drained();
            process.stdout.write(JSON.stringify({ statusCalls: sandbox.__statusCalls }));
            """
        )
        assert got["statusCalls"] == []

    def test_a_second_run_of_choices_says_it_again(self, run_page: Any) -> None:
        got = run_page(
            _PAGE
            + """
            await choose('en');
            sandbox.__fetchCalls[0].resolve({ status: 'success', persisted: false });
            await drained();
            await choose('zh-TW');
            sandbox.__fetchCalls[1].resolve({ status: 'success', persisted: false });
            await drained();
            process.stdout.write(JSON.stringify({ statusCalls: sandbox.__statusCalls }));
            """
        )
        assert got["statusCalls"] == [NOT_WRITTEN, NOT_WRITTEN]

    def test_the_queue_is_free_again_after_the_note(self, run_page: Any) -> None:
        got = run_page(
            _PAGE
            + """
            await choose('en');
            sandbox.__fetchCalls[0].resolve({ status: 'success', persisted: false });
            await drained();
            process.stdout.write(JSON.stringify({
              promise: manager._languagePersistPromise === null,
              pending: manager._pendingLanguagePreference,
            }));
            """
        )
        assert got == {"promise": True, "pending": None}


# ---------------------------------------------------------------------------
# The two halves, together
# ---------------------------------------------------------------------------
@needs_node
class TestTheAnswerOfTheRealRouteReachesThePage:
    """The page is fed what the real route answers, not what the test thinks it answers."""

    @pytest.mark.parametrize(
        ("content", "toasts"),
        [(BROKEN["line-that-is-no-toml"], [NOT_WRITTEN]), (VALID, [])],
        ids=["file-that-cannot-be-parsed", "good-file"],
    )
    def test_what_the_route_answers_is_what_the_page_acts_on(
        self,
        client: FlaskClient,
        open_manager: Any,
        run_page: Any,
        content: bytes,
        toasts: list[dict[str, str]],
    ) -> None:
        manager, _ = open_manager(content)
        answer = _post(client, manager, {"language": "en"}).get_json()
        got = run_page(
            _PAGE
            + f"""
            await choose('en');
            sandbox.__fetchCalls[0].resolve({json.dumps(answer)});
            await drained();
            process.stdout.write(JSON.stringify({{ statusCalls: sandbox.__statusCalls }}));
            """
        )
        assert got["statusCalls"] == toasts


# ---------------------------------------------------------------------------
# The words
# ---------------------------------------------------------------------------
class TestTheWordsAreTheOnesOfTheOtherSettings:
    def test_the_language_drain_uses_the_key_r1065_added(self) -> None:
        source = SETTINGS_MANAGER_JS.read_text(encoding="utf-8")
        start = source.index("async _drainLanguagePreferenceSaveQueue()")
        end = source.index("async _postLanguagePreference(", start)
        assert 't("settings.configNotPersisted")' in source[start:end]

    @pytest.mark.parametrize("language", ["en", "zh-CN", "zh-TW"])
    def test_the_key_exists_in_every_language(self, language: str) -> None:
        locales = SETTINGS_MANAGER_JS.parent.parent / "locales"
        tree = json.loads((locales / f"{language}.json").read_text("utf-8"))
        assert isinstance(tree["settings"]["configNotPersisted"], str)
