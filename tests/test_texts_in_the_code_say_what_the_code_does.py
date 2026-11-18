"""Texts inside the code say what the code does.

A read of the Swagger blocks, docstrings and dialog texts against the code they describe found
statements that the code did not back: a 404 that a route never returns, the folders that the
skill picker scans, and a confirmation dialog that named fewer settings than the reset wrote.
Each test below reads the fact from the code and checks that the text agrees.
"""

from __future__ import annotations

import ast
import json
import re
from pathlib import Path

import pytest
import yaml

REPO_ROOT = Path(__file__).resolve().parent.parent
PACKAGE = REPO_ROOT / "src" / "ai_intervention_agent"
ROUTES = PACKAGE / "web_ui_routes"
LOCALES = PACKAGE / "static" / "locales"

# Codes that only the route code itself produces. The others (400, 413, 429, 500) can also
# come from a shared helper, the request size limit or the rate limiter.
EXPLICIT_CODES = frozenset({403, 404, 422})

_CODE_LINE = re.compile(r"^\s{8,24}(\d{3}):\s*$", re.M)


def _read(path: Path) -> str:
    return path.read_text(encoding="utf-8")


def _route_files() -> list[Path]:
    return [*sorted(ROUTES.glob("*.py")), PACKAGE / "web_ui.py"]


def _documented_but_never_written(source: str) -> list[tuple[str, int]]:
    """``(function, code)`` for each 403, 404 or 422 in a Swagger block that the body never writes."""
    found: list[tuple[str, int]] = []
    for node in ast.walk(ast.parse(source)):
        if not isinstance(node, ast.FunctionDef):
            continue
        doc = ast.get_docstring(node, clean=False)
        if not doc or "---" not in doc:
            continue
        documented = {int(code) for code in _CODE_LINE.findall(doc.split("---", 1)[1])}
        written = {
            sub.value
            for stmt in node.body[1:]
            for sub in ast.walk(stmt)
            if isinstance(sub, ast.Constant)
            and isinstance(sub.value, int)
            and not isinstance(sub.value, bool)
        }
        found.extend(
            (node.name, code)
            for code in sorted(documented & EXPLICIT_CODES)
            if code not in written
        )
    return found


def _returned_but_not_documented(source: str) -> list[tuple[str, int]]:
    """``(function, status)`` for each literal 4xx or 5xx that a route returns but its Swagger block omits."""
    found: list[tuple[str, int]] = []
    for node in ast.walk(ast.parse(source)):
        if not isinstance(node, ast.FunctionDef):
            continue
        doc = ast.get_docstring(node, clean=False)
        if not doc or "---" not in doc:
            continue
        documented = {int(code) for code in _CODE_LINE.findall(doc.split("---", 1)[1])}
        returned = {
            sub.value.elts[-1].value
            for sub in ast.walk(node)
            if isinstance(sub, ast.Return)
            and isinstance(sub.value, ast.Tuple)
            and len(sub.value.elts) >= 2
            and isinstance(sub.value.elts[-1], ast.Constant)
            and isinstance(sub.value.elts[-1].value, int)
        }
        found.extend(
            (node.name, status)
            for status in sorted(returned - documented)
            if status >= 400
        )
    return found


class TestTheSwaggerBlocks:
    def test_a_documented_403_404_or_422_is_a_status_the_route_returns(self) -> None:
        problems = [
            f"{path.name}:{name} documents {code}"
            for path in _route_files()
            for name, code in _documented_but_never_written(_read(path))
        ]
        assert problems == []

    def test_the_check_sees_a_documented_status_that_the_code_never_writes(
        self,
    ) -> None:
        source = (
            "def route():\n"
            '    """Title\n'
            "    ---\n"
            "    responses:\n"
            "        200:\n"
            "            description: ok\n"
            "        404:\n"
            "            description: gone\n"
            '    """\n'
            "    return {}, 400\n"
            "\n"
            "def other():\n"
            '    """Title\n'
            "    ---\n"
            "    responses:\n"
            "        404:\n"
            "            description: gone\n"
            '    """\n'
            "    return {}, 404\n"
        )
        assert _documented_but_never_written(source) == [("route", 404)]

    def test_a_route_documents_every_error_status_that_it_returns(self) -> None:
        problems = [
            f"{path.name}:{name} returns {status} and does not document it"
            for path in _route_files()
            for name, status in _returned_but_not_documented(_read(path))
        ]
        assert problems == []

    def test_the_check_sees_a_returned_status_that_the_block_omits(self) -> None:
        source = (
            "def route():\n"
            '    """Title\n'
            "    ---\n"
            "    responses:\n"
            "        200:\n"
            "            description: ok\n"
            '    """\n'
            "    return {}, 500\n"
            "\n"
            "def documented():\n"
            '    """Title\n'
            "    ---\n"
            "    responses:\n"
            "        500:\n"
            "            description: broken\n"
            '    """\n'
            "    return {}, 500\n"
            "\n"
            "def success_only():\n"
            '    """Title\n'
            "    ---\n"
            "    responses:\n"
            "        200:\n"
            "            description: ok\n"
            '    """\n'
            "    return {}, 200\n"
        )
        assert _returned_but_not_documented(source) == [("route", 500)]

    def test_the_skills_route_names_every_folder_that_auto_scans(self) -> None:
        from ai_intervention_agent.skill_catalog import _AUTO_LOCATIONS

        text = _read(ROUTES / "skills.py")
        missing = sorted({rel for _scope, rel in _AUTO_LOCATIONS if rel not in text})
        assert missing == []


def _keys_written_by_the_reset() -> list[str]:
    tree = ast.parse(_read(ROUTES / "notification.py"))
    for node in ast.walk(tree):
        if isinstance(node, ast.FunctionDef) and node.name == "reset_feedback_config":
            for sub in ast.walk(node):
                if (
                    isinstance(sub, ast.Assign)
                    and any(
                        isinstance(t, ast.Name) and t.id == "defaults"
                        for t in sub.targets
                    )
                    and isinstance(sub.value, ast.Dict)
                ):
                    return [
                        k.value
                        for k in sub.value.keys
                        if isinstance(k, ast.Constant) and isinstance(k.value, str)
                    ]
    raise AssertionError("reset_feedback_config has no `defaults` dict")


# What each locale calls the settings that the page does not show.
HIDDEN_SETTING_WORDS = {
    "backend_max_wait": {
        "en": "maximum wait",
        "zh-CN": "等待上限",
        "zh-TW": "等待上限",
    },
    "skill_dirs": {
        "en": "skill folders",
        "zh-CN": "技能目录",
        "zh-TW": "技能目錄",
    },
    "local_image_dirs": {
        "en": "local image folders",
        "zh-CN": "本地图片目录",
        "zh-TW": "本機圖片目錄",
    },
}

# What each locale calls the settings that the page shows.
SHOWN_SETTING_WORDS = {
    "frontend_countdown": {
        "en": "auto-reply countdown",
        "zh-CN": "自动回复的倒计时",
        "zh-TW": "自動回覆的倒數計時",
    },
    "resubmit_prompt": {
        "en": "countdown and text",
        "zh-CN": "倒计时和内容",
        "zh-TW": "倒數計時和內容",
    },
    "resubmit_followups": {
        "en": "2nd auto-reply",
        "zh-CN": "第 2 次起换的说法",
        "zh-TW": "第 2 次起換的說法",
    },
    "resubmit_mode": {
        "en": "after the last sentence",
        "zh-CN": "用完最后一句之后",
        "zh-TW": "用完最後一句之後",
    },
    "prompt_suffix": {
        "en": "text added to every reply",
        "zh-CN": "回复附加语",
        "zh-TW": "回覆附加語",
    },
    "prompt_suffix_presets": {
        "en": "different text for some questions",
        "zh-CN": "特定提问换的附加语",
        "zh-TW": "特定提問換的附加語",
    },
}


class TestTheResetConfirmation:
    def test_the_dialog_names_every_setting_that_the_reset_writes(self) -> None:
        named = sorted([*HIDDEN_SETTING_WORDS, *SHOWN_SETTING_WORDS])
        assert named == sorted(_keys_written_by_the_reset()), (
            "The reset writes a key that the dialog does not name (or the dialog names "
            "one that the reset no longer writes). Update the dialog texts in the three "
            "locale files and the two word lists."
        )

    @pytest.mark.parametrize("locale", ["en", "zh-CN", "zh-TW"])
    def test_the_dialog_names_each_setting_that_the_page_shows(
        self, locale: str
    ) -> None:
        text = json.loads(_read(LOCALES / f"{locale}.json"))["settings"][
            "resetFeedbackConfirm"
        ]
        for key, words in SHOWN_SETTING_WORDS.items():
            assert words[locale].lower() in text.lower(), (locale, key)

    def test_the_page_hides_exactly_the_settings_that_the_dialog_names(self) -> None:
        script = _read(PACKAGE / "static" / "js" / "settings-manager.js")
        hidden = sorted(k for k in _keys_written_by_the_reset() if k not in script)
        assert hidden == sorted(HIDDEN_SETTING_WORDS), (
            "The reset writes a key that the settings page does not use (or the page "
            "now shows one that the dialog names). Update the dialog texts in the "
            "three locale files and HIDDEN_SETTING_WORDS."
        )

    @pytest.mark.parametrize("locale", ["en", "zh-CN", "zh-TW"])
    def test_the_dialog_names_each_setting_that_the_page_hides(
        self, locale: str
    ) -> None:
        text = json.loads(_read(LOCALES / f"{locale}.json"))["settings"][
            "resetFeedbackConfirm"
        ]
        for key, words in HIDDEN_SETTING_WORDS.items():
            assert words[locale] in text, (locale, key)


@pytest.fixture(scope="module")
def client():
    from ai_intervention_agent.web_ui import WebFeedbackUI

    ui = WebFeedbackUI(prompt="texts", task_id="texts-in-the-code", port=19641)
    ui.app.config["TESTING"] = True
    ui.limiter.enabled = False
    return ui.app.test_client()


def _swagger(path: Path, function_name: str) -> dict:
    tree = ast.parse(_read(path))
    function = next(
        node
        for node in ast.walk(tree)
        if isinstance(node, ast.FunctionDef) and node.name == function_name
    )
    doc = ast.get_docstring(function, clean=False)
    assert doc and "---" in doc, f"{function_name} has no Swagger block"
    return yaml.safe_load(doc.split("---", 1)[1])


class TestTheMetricsTexts:
    def test_the_notification_histogram_help_names_its_own_buckets(self) -> None:
        from ai_intervention_agent.notification_manager import NotificationManager

        buckets = NotificationManager._DEFAULT_LATENCY_BUCKETS_SECONDS
        assert (buckets[0], buckets[-1]) == (0.05, 10.0)
        source = _read(ROUTES / "system.py")
        assert "Buckets run from 0.05s to 10s" in source
        assert "aligned with MCP tool" not in source

    def test_the_formatter_doc_points_at_the_histogram_formatter(self) -> None:
        from ai_intervention_agent.web_ui_routes import system

        doc = system._format_prom_metric.__doc__ or ""
        assert "_format_prom_histogram_family" in doc
        assert callable(system._format_prom_histogram_family)
        assert "只用 counter + gauge" not in doc


class TestTheLogTextOrder:
    def test_the_first_sentence_says_the_order_the_code_runs(self) -> None:
        from ai_intervention_agent.enhanced_logging import sanitize_log_text

        first = (sanitize_log_text.__doc__ or "").splitlines()[0]
        assert "先脱敏，再" in first
        key = "sk-" + "a1B2c3D4e5F6g7H8i9J0k1L2"
        line = sanitize_log_text(f"first\n{key}")
        assert "***REDACTED***" in line
        assert key not in line


class TestTheWebUiDocstrings:
    def test_the_version_comes_from_the_package_metadata_first(self) -> None:
        source = _read(PACKAGE / "web_ui.py")
        body = source.split("def get_project_version()", 1)[1].split("\n\n\n", 1)[0]
        assert body.index("importlib.metadata") < body.index("pyproject.toml")
        tree = ast.parse(source)
        capabilities = next(
            node
            for node in ast.walk(tree)
            if isinstance(node, ast.FunctionDef) and node.name == "capabilities"
        )
        doc = ast.get_docstring(capabilities) or ""
        assert doc.index("元数据") < doc.index("pyproject.toml")

    def test_the_template_context_doc_names_every_variable_that_is_not_a_version(
        self,
    ) -> None:
        tree = ast.parse(_read(PACKAGE / "web_ui.py"))
        function = next(
            node
            for node in ast.walk(tree)
            if isinstance(node, ast.FunctionDef)
            and node.name == "_get_template_context"
        )
        doc = ast.get_docstring(function) or ""
        keys = {
            key.value
            for node in ast.walk(function)
            if isinstance(node, ast.Return) and isinstance(node.value, ast.Dict)
            for key in node.value.keys
            if isinstance(key, ast.Constant) and isinstance(key.value, str)
        }
        assert keys
        assert [
            key
            for key in sorted(keys)
            if not key.endswith("_version") and key not in doc
        ] == []

    def test_the_hook_doc_says_when_the_callbacks_register(self) -> None:
        from ai_intervention_agent.web_ui import WebFeedbackUI

        doc = WebFeedbackUI._ensure_base_config_runtime_hooks_registered.__doc__ or ""
        assert "first HTTP request" in doc
        assert "touches config" not in doc
        assert "_ensure_base_config_runtime_hooks_registered" in _read(
            PACKAGE / "web_ui_security.py"
        )


class TestTheSkillsRouteDoc:
    def test_a_scan_failure_is_an_empty_list_and_not_a_500(
        self, client, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        from ai_intervention_agent import skill_catalog

        def boom(*_args: object, **_kwargs: object) -> None:
            raise RuntimeError("the folder cannot be read")

        skill_catalog.invalidate_cache()
        monkeypatch.setattr(skill_catalog, "scan_roots", boom)
        try:
            response = client.get("/api/skills")
        finally:
            skill_catalog.invalidate_cache()
        assert response.status_code == 200
        assert response.get_json() == {
            "status": "success",
            "skills": [],
            "truncated": False,
        }
        spec = _swagger(ROUTES / "skills.py", "get_skills")
        assert "扫描目录出错不是 500" in spec["responses"][500]["description"]


class TestTheFeedbackUpdateDoc:
    FUNCTION = "update_content"

    def test_the_block_makes_the_prompt_required_and_the_handler_agrees(
        self, client
    ) -> None:
        spec = _swagger(ROUTES / "feedback.py", self.FUNCTION)
        body = next(item for item in spec["parameters"] if item["in"] == "body")
        assert body["schema"]["required"] == ["prompt"]
        answer = client.post("/api/update", json={})
        assert answer.status_code == 400
        assert answer.get_json()["error"] == "missing_field"

    def test_the_block_names_every_error_code_the_handler_writes(self) -> None:
        spec = _swagger(ROUTES / "feedback.py", self.FUNCTION)
        source = _read(ROUTES / "feedback.py")
        tree = ast.parse(source)
        function = next(
            node
            for node in ast.walk(tree)
            if isinstance(node, ast.FunctionDef) and node.name == self.FUNCTION
        )
        written = set(
            re.findall(
                r'"error": "([a-z_]+)"', ast.get_source_segment(source, function) or ""
            )
        )
        documented = {
            code
            for status in (400, 500)
            for code in spec["responses"][status]["schema"]["properties"]["error"][
                "enum"
            ]
        }
        assert written
        assert documented == written

    def test_the_success_block_lists_every_field_of_the_answer(self, client) -> None:
        spec = _swagger(ROUTES / "feedback.py", self.FUNCTION)
        answer = client.post("/api/update", json={"prompt": "p"})
        assert answer.status_code == 200
        body = answer.get_json()
        properties = spec["responses"][200]["schema"]["properties"]
        assert sorted(properties) == sorted(body)
        assert body["task_id"] is None
        assert properties["task_id"]["nullable"] is True

    def test_the_options_text_matches_what_the_handler_keeps(self, client) -> None:
        spec = _swagger(ROUTES / "feedback.py", self.FUNCTION)
        body = next(item for item in spec["parameters"] if item["in"] == "body")
        text = body["schema"]["properties"]["predefined_options"]["description"]
        assert "复选框" in text
        assert "500" in text
        answer = client.post(
            "/api/update",
            json={
                "prompt": "p",
                "predefined_options": ["  a ", "", 3, "x" * 600],
            },
        )
        assert answer.get_json()["predefined_options"] == ["a", "x" * 500 + "..."]

    def test_no_route_text_calls_the_options_chips(self) -> None:
        found = [
            f"{path.name}:{number}"
            for path in _route_files()
            for number, line in enumerate(_read(path).splitlines(), 1)
            if re.search(r"\bchips?\b", line, re.I)
        ]
        assert found == []


def _locale(language: str) -> dict:
    return json.loads(_read(LOCALES / f"{language}.json"))


class TestTheNotificationHints:
    """A hint that names a setting uses the label that the page shows for it."""

    @pytest.mark.parametrize("language", ["en", "zh-CN", "zh-TW"])
    def test_the_test_hint_names_both_switches_by_their_labels(
        self, language: str
    ) -> None:
        data = _locale(language)
        text = data["status"]["testNotifyNotShown"]
        for key in ("enableNotify", "desktopNotify"):
            assert data["settings"][key] in text

    @pytest.mark.parametrize("language", ["en", "zh-CN", "zh-TW"])
    def test_the_permission_hint_names_the_setting_that_is_off(
        self, language: str
    ) -> None:
        data = _locale(language)
        text = data["status"]["notifFallbackPermDisabled"]
        assert data["settings"]["autoPermission"] in text

    def test_the_code_gives_that_reason_when_the_auto_request_switch_is_off(
        self,
    ) -> None:
        source = _read(PACKAGE / "static" / "js" / "notification-manager.js")
        at = source.index("reason: 'permission_disabled'")
        before = source[max(0, at - 900) : at]
        switch = "if (this.config.autoRequestPermission) {"
        assert switch in before
        assert before.rindex("} else {") > before.rindex(switch)


class TestTheDocsNameTheKeyWithItsSection:
    def test_the_key_lives_in_the_network_security_section(self) -> None:
        from ai_intervention_agent.shared_types import NetworkSecuritySectionConfig

        assert "bind_interface" in NetworkSecuritySectionConfig.model_fields

    @pytest.mark.parametrize("name", ["README.md", "README.zh-CN.md"])
    def test_the_readme_writes_the_bind_key_with_its_section(self, name: str) -> None:
        text = _read(REPO_ROOT / name)
        assert "`network_security.bind_interface`" in text
        assert "`bind_interface`" not in text


class TestTheContributorGuideNamesRealPaths:
    GUIDES = (
        "contributor-guide-invariant-tests.md",
        "contributor-guide-invariant-tests.zh-CN.md",
    )

    @pytest.mark.parametrize("name", GUIDES)
    def test_the_guide_names_the_folder_that_the_sse_test_walks(
        self, name: str
    ) -> None:
        text = _read(REPO_ROOT / "docs" / name)
        walker = _read(REPO_ROOT / "tests" / "test_sse_event_schemas_r198.py")
        assert 'REPO_ROOT / "src" / "ai_intervention_agent"' in walker
        assert "`src/ai_intervention_agent/**/*.py`" in text
        assert "`src/**/*.py`" not in text

    @pytest.mark.parametrize("name", GUIDES)
    def test_the_guide_names_the_file_of_the_snapshot_type(self, name: str) -> None:
        text = _read(REPO_ROOT / "docs" / name)
        assert "class SSEBusStatsSnapshot" in _read(ROUTES / "task.py")
        assert "`web_ui_routes/task.py`" in text


class TestTheLanguageRowOfTheConfigurationGuide:
    def test_an_open_page_shows_a_toast_and_the_panel_follows_the_server(self) -> None:
        page = _read(PACKAGE / "static" / "js" / "multi_task.js")
        start = page.index('source.addEventListener("config_changed"')
        handler = page[start : page.index('source.addEventListener("heartbeat"', start)]
        assert "status.configChangedReload" in handler
        assert "setLang" not in handler
        panel = _read(REPO_ROOT / "packages" / "vscode" / "webview-ui.js")
        start = panel.index("source.addEventListener('config_changed'")
        assert "syncServerLanguage()" in panel[start : start + 250]

    @pytest.mark.parametrize(
        ("name", "words"),
        [
            ("configuration.md", ("already open", "refresh", "VS Code panel")),
            ("configuration.zh-CN.md", ("已经打开", "刷新", "VS Code 面板")),
        ],
    )
    def test_the_row_says_so(self, name: str, words: tuple[str, ...]) -> None:
        text = _read(REPO_ROOT / "docs" / name)
        row = next(line for line in text.splitlines() if "`web_ui.language`" in line)
        assert all(word in row for word in words)
