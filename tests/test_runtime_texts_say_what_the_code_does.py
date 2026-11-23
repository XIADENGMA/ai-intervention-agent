"""Docstrings, comments, and Swagger texts of the runtime code say what the code does.

A third read of the source found texts that the code did not back. A 409 that also
answers an oversized prompt. A claim that CSS and JavaScript files need a CSP nonce.
Enum docstrings that listed values the manager never reads. A lock class that the
config manager re-exports but does not use. Each test reads the fact from the code
and checks that the text agrees with it.
"""

from __future__ import annotations

import ast
import asyncio
import importlib.util
import inspect
import json
import re
import socket
import subprocess
import sys
from html.parser import HTMLParser
from pathlib import Path
from types import ModuleType, SimpleNamespace
from typing import Any, cast
from unittest import mock

import pytest
import yaml

REPO_ROOT = Path(__file__).resolve().parent.parent
PACKAGE = REPO_ROOT / "src" / "ai_intervention_agent"
ROUTES = PACKAGE / "web_ui_routes"
SCRIPTS = REPO_ROOT / "scripts"
VSCODE = REPO_ROOT / "packages" / "vscode"
WORKFLOWS = REPO_ROOT / ".github" / "workflows"


def _read(path: Path) -> str:
    return path.read_text(encoding="utf-8")


def _find(path: Path, name: str) -> ast.AST:
    for node in ast.walk(ast.parse(_read(path))):
        if (
            isinstance(node, ast.FunctionDef | ast.AsyncFunctionDef | ast.ClassDef)
            and node.name == name
        ):
            return node
    raise AssertionError(f"{name} is not defined in {path.name}")


def _docstring(path: Path, name: str) -> str:
    node = _find(path, name)
    assert isinstance(node, ast.FunctionDef | ast.AsyncFunctionDef | ast.ClassDef)
    return ast.get_docstring(node, clean=False) or ""


def _flat(text: str) -> str:
    """The text with every run of white space (line breaks included) as one space."""
    return " ".join(text.split())


def _source_of(path: Path, name: str) -> str:
    segment = ast.get_source_segment(_read(path), _find(path, name))
    assert segment is not None
    return segment


def _swagger(path: Path, function_name: str) -> dict[str, Any]:
    doc = _docstring(path, function_name)
    assert "---" in doc, f"{function_name} has no Swagger block"
    return yaml.safe_load(doc.split("---", 1)[1])


def _body_properties(spec: dict[str, Any]) -> dict[str, Any]:
    body = next(item for item in spec["parameters"] if item["in"] == "body")
    return body["schema"]["properties"]


def _script(name: str) -> ModuleType:
    spec = importlib.util.spec_from_file_location(
        f"_runtime_texts_{name}", SCRIPTS / f"{name}.py"
    )
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    return module


@pytest.fixture(scope="module")
def client():
    from ai_intervention_agent.web_ui import WebFeedbackUI

    ui = WebFeedbackUI(prompt="texts", task_id="runtime-texts", port=19642)
    ui.app.config["TESTING"] = True
    ui.limiter.enabled = False
    return ui.app.test_client()


class TestTheCreateTaskDoc:
    FILE = ROUTES / "task.py"

    def test_the_409_text_names_each_reason_the_queue_has(self) -> None:
        from ai_intervention_agent import task_queue

        spec = _swagger(self.FILE, "create_task")
        answer = spec["responses"][409]
        assert task_queue._PROMPT_REJECT_BYTES == 10 * 1024 * 1024
        for part in ("任务 ID 重复", "已达上限", "10 MB"):
            assert part in answer["description"], part
        assert "三种原因" in answer["schema"]["properties"]["error"]["description"]

    def test_an_oversized_prompt_gets_that_409(self, client) -> None:
        from ai_intervention_agent import task_queue

        prompt = "x" * (task_queue._PROMPT_REJECT_BYTES + 1)
        answer = client.post(
            "/api/tasks", json={"task_id": "runtime-texts-big", "prompt": prompt}
        )
        assert answer.status_code == 409
        assert answer.get_json() == {
            "success": False,
            "error": "任务队列已满或任务ID重复",
        }

    def test_the_timeout_text_names_the_setting_and_the_factory_value(self) -> None:
        from ai_intervention_agent.runtime_constants import (
            AUTO_RESUBMIT_TIMEOUT_DEFAULT,
        )

        text = _body_properties(_swagger(self.FILE, "create_task"))[
            "auto_resubmit_timeout"
        ]["description"]
        assert "feedback.frontend_countdown" in text
        assert f"出厂值是 {AUTO_RESUBMIT_TIMEOUT_DEFAULT}" in text

    def test_a_task_without_a_timeout_gets_the_configured_default(self, client) -> None:
        from ai_intervention_agent.task_queue_singleton import get_task_queue
        from ai_intervention_agent.web_ui import (
            _get_default_auto_resubmit_timeout_from_config,
        )

        task_id = "runtime-texts-default"
        try:
            created = client.post(
                "/api/tasks", json={"task_id": task_id, "prompt": "hi"}
            )
            assert created.status_code == 200
            task = client.get(f"/api/tasks/{task_id}").get_json()["task"]
            assert (
                task["auto_resubmit_timeout"]
                == _get_default_auto_resubmit_timeout_from_config()
            )
        finally:
            get_task_queue().remove_task(task_id)

    def test_the_422_text_says_that_typing_has_no_button_and_no_counter(
        self, client
    ) -> None:
        from ai_intervention_agent.task_queue_singleton import get_task_queue

        text = _flat(_docstring(ROUTES / "task.py", "extend_task_deadline"))
        assert "输入延长没有按钮" in text
        assert "页面靠 reason 为 typing 的 422" in text
        task_id = "runtime-texts-extend"
        try:
            made = client.post(
                "/api/tasks",
                json={"task_id": task_id, "prompt": "hi", "auto_resubmit_timeout": 60},
            )
            assert made.status_code == 200
            extended = client.post(
                f"/api/tasks/{task_id}/extend", json={"reason": "typing"}
            )
            assert extended.status_code == 200
            body = extended.get_json()
            task = client.get(f"/api/tasks/{task_id}").get_json()["task"]
        finally:
            get_task_queue().remove_task(task_id)
        assert body["extends_used"] == 0
        assert not [key for key in {*body, *task} if "typing" in key]


class TestTheAnswerHelperDoc:
    def _answer(self, task: object) -> tuple[dict[str, Any], int]:
        from flask import Flask

        from ai_intervention_agent.web_ui_routes._task_answer import (
            refused_answer_response,
        )

        queue = SimpleNamespace(get_task=lambda _task_id: task)
        with Flask(__name__).test_request_context():
            result = refused_answer_response(cast(Any, queue), "t")
            response, status = cast(tuple[Any, int], result)
            return response.get_json(), status

    def test_the_404_has_two_fields_and_the_409_has_four(self) -> None:
        body, status = self._answer(None)
        assert status == 404
        assert set(body) == {"success", "error"}
        body, status = self._answer(object())
        assert status == 409
        assert set(body) == {"success", "status", "error", "message"}

    def test_the_docstring_says_which_envelope_belongs_to_which_status(self) -> None:
        text = _flat(_docstring(ROUTES / "_task_answer.py", "refused_answer_response"))
        assert "409 的信封与 413 相同" in text
        assert "404 只有 ``success`` 和 ``error``" in text


class TestTheStaticRoutesDoc:
    def test_same_origin_files_need_no_nonce(self, client) -> None:
        header = client.get("/").headers["Content-Security-Policy"]
        directives = {
            parts[0]: parts[1:]
            for parts in (part.split() for part in header.split(";"))
            if parts
        }
        assert "'self'" in directives["style-src"]
        assert not [v for v in directives["style-src"] if v.startswith("'nonce-")]
        assert "'self'" in directives["script-src"]
        assert [v for v in directives["script-src"] if v.startswith("'nonce-")]

    def test_the_docstrings_say_so(self) -> None:
        source = _read(ROUTES / "static.py")
        assert "同源 CSS 文件不需要 nonce" in source
        assert "同源 JS 文件不需要 nonce" in source
        assert "通过CSP nonce验证安全性" not in source


class TestTheSoundVolumeDoc:
    def test_the_text_matches_the_player_and_the_other_switches(self) -> None:
        props = _body_properties(
            _swagger(ROUTES / "notification.py", "update_notification_config")
        )
        text = props["soundVolume"]["description"]
        assert "等价" not in text
        for word in ("Web Audio", "HTMLAudioElement.volume", "soundEnabled=false"):
            assert word in text, word
        assert "soundMute" in text
        assert "soundMute" in props and "soundEnabled" in props
        player = _read(PACKAGE / "static" / "js" / "notification-manager.js")
        assert "gainNode.gain.value" in player
        assert "audio.volume =" in player


class TestTheServerInfoTexts:
    def test_running_means_that_a_port_accepts_a_tcp_connection(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        import ai_intervention_agent.server as server

        # An autouse fixture swaps the probe for a stub that always answers "offline"
        # once this module is imported. Undo it to call the real function.
        monkeypatch.undo()
        probe = server._web_ui_up

        with socket.socket() as listener:
            listener.bind(("127.0.0.1", 0))
            listener.listen(1)
            port = listener.getsockname()[1]
            assert probe("127.0.0.1", port) is True
        assert probe("127.0.0.1", port) is False

    def test_the_docstring_the_resource_text_and_the_docs_say_so(self) -> None:
        assert "TCP connection" in _flat(
            _docstring(PACKAGE / "server.py", "_web_ui_up")
        )
        assert "running: true when the port accepts a TCP connection" in _read(
            PACKAGE / "server.py"
        )
        assert "(true when the port accepts a TCP connection)" in _read(
            REPO_ROOT / "docs" / "mcp_tools.md"
        )
        assert "（端口能建立 TCP 连接时为 true）" in _read(
            REPO_ROOT / "docs" / "mcp_tools.zh-CN.md"
        )


class TestTheFeedbackCounterComment:
    def test_the_comment_sits_between_the_two_calls_it_describes(self) -> None:
        marker = "# 正常无人回答不算调用失败："
        before, after = _read(PACKAGE / "server_feedback.py").split(marker, 1)
        assert before.rstrip().endswith('_bump_feedback_counter("failed_total")')
        first, second = after.split("\n")[:2]
        assert (
            first.strip() == "failed_total 仍加一，连续失败次数清零；按轮次选重调文案。"
        )
        assert second.strip() == "_FAILURE_STREAK.clear()"


class TestTheConfigManagerTexts:
    def _methods(self) -> dict[str, ast.FunctionDef]:
        tree = ast.parse(_read(PACKAGE / "config_manager.py"))
        manager = next(
            node
            for node in tree.body
            if isinstance(node, ast.ClassDef) and node.name == "ConfigManager"
        )
        return {
            node.name: node
            for node in manager.body
            if isinstance(node, ast.FunctionDef)
        }

    @staticmethod
    def _self_calls(function: ast.FunctionDef) -> set[str]:
        return {
            node.func.attr
            for node in ast.walk(function)
            if isinstance(node, ast.Call)
            and isinstance(node.func, ast.Attribute)
            and isinstance(node.func.value, ast.Name)
            and node.func.value.id == "self"
        }

    def test_the_lock_comment_names_the_methods_that_save(self) -> None:
        methods = self._methods()
        for name in ("set", "update", "update_section"):
            assert "_save_config" in self._self_calls(methods[name]), name
        for name in ("update", "update_section"):
            assert "set" not in self._self_calls(methods[name]), name
        assert "set()、update() 和 update_section() 在持有 self._lock" in _read(
            PACKAGE / "config_manager.py"
        )

    def test_a_network_security_write_moves_the_epoch_and_other_sections_do_not(
        self, tmp_path: Path
    ) -> None:
        from ai_intervention_agent.config_manager import ConfigManager

        path = tmp_path / "config.toml"
        path.write_text("[notification]\nsound_volume = 80\n", encoding="utf-8")
        config = ConfigManager(str(path))
        start = config.cache_epoch
        config.set("notification.sound_volume", 70, save=False)
        assert config.cache_epoch == start
        config.set("network_security.bind_interface", "127.0.0.1", save=False)
        assert config.cache_epoch == start + 1

    def test_the_epoch_docstring_names_what_moves_it(self) -> None:
        from ai_intervention_agent.config_manager import ConfigManager

        text = ConfigManager.cache_epoch.__doc__ or ""
        assert "invalidate_all_caches()" in text
        assert "network_security" in text
        assert "整体替换" not in text.splitlines()[0]


class TestTheLockTexts:
    def test_the_config_manager_re_exports_the_lock_and_never_builds_one(self) -> None:
        from ai_intervention_agent import config_manager, rw_lock

        assert config_manager.ReadWriteLock is rw_lock.ReadWriteLock
        built = [
            node.lineno
            for node in ast.walk(ast.parse(_read(PACKAGE / "config_manager.py")))
            if isinstance(node, ast.Call)
            and isinstance(node.func, ast.Name)
            and node.func.id == "ReadWriteLock"
        ]
        assert built == []
        assert "ReadWriteLock()" in _read(PACKAGE / "task_queue.py")

    def test_the_module_docstring_says_who_uses_it(self) -> None:
        doc = ast.get_docstring(ast.parse(_read(PACKAGE / "rw_lock.py"))) or ""
        assert "task queue" in doc
        assert "does not use the lock" in doc


class TestTheNotificationTexts:
    FILE = PACKAGE / "notification_manager.py"

    def test_nothing_reads_the_priority_or_the_two_unused_worker_fields(self) -> None:
        names = {"priority", "_worker_thread", "_stop_event"}
        reads = [
            f"{path.name}:{node.lineno} .{node.attr}"
            for path in sorted(PACKAGE.rglob("*.py"))
            for node in ast.walk(ast.parse(_read(path)))
            if isinstance(node, ast.Attribute)
            and isinstance(node.ctx, ast.Load)
            and node.attr in names
        ]
        assert reads == [], (
            "A text in notification_models.py or notification_manager.py says that "
            "these attributes are never read. Update it with the code."
        )

    def test_the_manager_handles_two_triggers_and_the_docstrings_say_so(self) -> None:
        sent = _source_of(self.FILE, "send_notification")
        assert set(re.findall(r"NotificationTrigger\.(\w+)", sent)) == {
            "IMMEDIATE",
            "DELAYED",
        }
        models = PACKAGE / "notification_models.py"
        assert "只处理 ``IMMEDIATE`` 和 ``DELAYED``" in _flat(
            _docstring(models, "NotificationTrigger")
        )
        assert "发送流程不读它" in _flat(_docstring(models, "NotificationPriority"))

    def test_the_retry_jitter_has_its_comment_and_the_method_points_to_it(self) -> None:
        source = _read(self.FILE)
        head = source.split("_RETRY_DELAY_JITTER_RATIO = 0.5", 1)[0].rstrip()
        comment: list[str] = []
        for line in reversed(head.splitlines()):
            if not line.lstrip().startswith("#"):
                break
            comment.append(line)
        assert "随机抖动" in "".join(comment)
        assert "上方的注释" in _flat(_docstring(self.FILE, "_schedule_retry"))

    def test_the_close_helper_names_the_client_that_bark_really_holds(self) -> None:
        providers = _read(PACKAGE / "notification_providers.py")
        assert "self.session = httpx.Client(" in providers
        assert "httpx.Client" in _docstring(self.FILE, "_safe_close_provider")
        assert "requests.Session" not in providers + _read(self.FILE)

    def test_the_system_provider_is_made_whatever_the_switch_says(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        from ai_intervention_agent import notification_providers as module

        stub = SimpleNamespace(supported=True)
        monkeypatch.setattr(module, "SystemNotificationProvider", lambda _config: stub)
        config = SimpleNamespace(
            web_enabled=False,
            sound_enabled=False,
            bark_enabled=False,
            system_enabled=False,
        )
        assert module.create_notification_providers(config) == {
            module.NotificationType.SYSTEM: stub
        }
        assert "system_enabled" in _source_of(self.FILE, "send_notification")
        doc = _docstring(
            PACKAGE / "notification_providers.py", "create_notification_providers"
        )
        assert "``NotificationManager.send_notification``" in _flat(doc)


class TestTheVsCodeTexts:
    FIRST = "Webview page created; waiting for its script"
    SECOND = "Webview script ready"

    @pytest.mark.parametrize("name", ["", ".zh-cn", ".zh-tw"])
    def test_each_bundle_has_the_two_readiness_texts(self, name: str) -> None:
        bundle = json.loads(_read(VSCODE / "l10n" / f"bundle.l10n{name}.json"))
        assert "Webview ready" not in bundle
        for key in (self.FIRST, self.SECOND):
            assert bundle[key], key
            assert (bundle[key] != key) == bool(name), (name, key)

    def test_the_first_text_is_logged_before_the_script_reports(self) -> None:
        source = _read(VSCODE / "webview.ts")
        assert 'l10n.t("Webview ready")' not in source
        assert source.index(self.FIRST) < source.index(f'l10n.t("{self.SECOND}")')

    def test_the_typing_comment_names_the_server_constant_that_exists(self) -> None:
        assert re.search(
            r"^BACKEND_BUFFER\b", _read(PACKAGE / "runtime_constants.py"), re.M
        )
        assert "runtime_constants.py" in _read(VSCODE / "webview-ui.js")


class TestTheScriptTexts:
    def test_the_brand_colour_check_scans_the_package_css_only(self) -> None:
        module = _script("check_brand_color_consistency")
        assert module.DEFAULT_ROOT == "src/ai_intervention_agent/static/css"
        assert "`src/ai_intervention_agent/static/css/`" in _read(SCRIPTS / "README.md")
        assert (REPO_ROOT / "packages" / "vscode" / "webview.css").exists()
        assert not (REPO_ROOT / module.DEFAULT_ROOT / "webview.css").exists()

    def test_the_gate_text_says_local_mode_writes_files(self) -> None:
        gate = _read(SCRIPTS / "ci_gate.py")
        assert 'minify_cmd.append("--check")' in gate
        assert 'precompress_cmd.append("--check")' in gate
        assert "minified and precompressed assets" in _read(SCRIPTS / "README.md")
        bump = _read(SCRIPTS / "bump_version.py")
        assert '["uv", "run", "--frozen", "python", "scripts/ci_gate.py"]' in bump
        assert "本地模式：会修格式并重新生成压缩资源" in bump

    def test_the_silent_failure_check_compares_file_and_function_not_lines(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        module = _script("silent_failure_audit")
        site = {"file": "a.py", "lineno": 3, "qualified_name": "f"}

        def check(current: list[dict[str, Any]], baseline: list[dict[str, Any]]) -> int:
            monkeypatch.setattr(module, "scan_repo", lambda: current)
            monkeypatch.setattr(module, "load_baseline", lambda: baseline)
            return module.cmd_check()

        assert check([site], [site]) == 0
        assert check([{**site, "lineno": 99}], [site]) == 0
        assert check([site], []) == 1
        assert check([], [site]) == 1
        assert "``(文件, 函数名)``" in _flat(
            _docstring(SCRIPTS / "silent_failure_audit.py", "cmd_check")
        )

    def test_strict_fails_only_for_an_open_item_without_a_changelog_entry(
        self, tmp_path: Path, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        module = _script("audit_todo_status")
        todo = tmp_path / "TODO.md"
        changelog = tmp_path / "CHANGELOG.md"
        changelog.write_text("# Changelog\n", encoding="utf-8")
        monkeypatch.setattr(module, "TODO_MD", todo)
        monkeypatch.setattr(module, "CHANGELOG_MD", changelog)
        monkeypatch.setattr(sys, "argv", ["audit_todo_status.py", "--strict"])
        todo.write_text("- [x] 已经做完的事\n", encoding="utf-8")
        assert module.main() == 0
        todo.write_text("- [ ] 还没做的事\n", encoding="utf-8")
        assert module.main() == 1
        assert "在 CHANGELOG.md 里找不到对应条目" in _read(
            SCRIPTS / "audit_todo_status.py"
        )

    def test_the_warning_for_a_missing_todo_file_is_plain_chinese(
        self,
        tmp_path: Path,
        monkeypatch: pytest.MonkeyPatch,
        capsys: pytest.CaptureFixture[str],
    ) -> None:
        module = _script("audit_todo_status")
        monkeypatch.setattr(module, "TODO_MD", tmp_path / "TODO.md")
        monkeypatch.setattr(sys, "argv", ["audit_todo_status.py"])
        assert module.main() == 0
        err = capsys.readouterr().err
        assert "TODO.md 不存在" in err
        assert ".gitignore" in err
        assert "user scratchpad" not in err
        assert "本工具" not in err


def _locale(name: str) -> dict[str, Any]:
    return json.loads(_read(PACKAGE / "static" / "locales" / f"{name}.json"))


def _panel_locale(name: str) -> dict[str, Any]:
    return json.loads(_read(VSCODE / "locales" / f"{name}.json"))


def _leaf(data: Any, dotted_suffix: str) -> str:
    """The one string whose key path ends with ``dotted_suffix``."""
    found: list[str] = []

    def walk(node: Any, path: str) -> None:
        if isinstance(node, dict):
            for key, value in node.items():
                walk(value, f"{path}.{key}" if path else key)
        elif isinstance(node, str) and path.endswith(dotted_suffix):
            found.append(node)

    walk(data, "")
    assert len(found) == 1, (dotted_suffix, found)
    return found[0]


class TestTheLocaleTexts:
    def test_the_drop_zone_names_every_type_the_page_accepts(self) -> None:
        script = _read(PACKAGE / "static" / "js" / "validation-utils.js")
        block = re.search(r"SUPPORTED_IMAGE_TYPES = \[(.*?)\]", script, re.DOTALL)
        assert block
        kinds = {
            "JPG" if kind in {"jpeg", "jpg"} else kind.upper()
            for kind in re.findall(r"image/(\w+)", block.group(1))
        }
        assert kinds == {"JPG", "PNG", "GIF", "WEBP", "BMP"}
        for name in ("en", "zh-CN", "zh-TW"):
            text = _locale(name)["page"]["dragFormat"]
            for kind in kinds:
                assert kind in text, (name, kind)
        assert "Supports JPG, PNG, GIF, WEBP, BMP" in _read(
            PACKAGE / "templates" / "web_ui.html"
        )

    def test_the_language_list_names_each_language_in_its_own_script(self) -> None:
        for name in ("en", "zh-CN", "zh-TW"):
            settings = _locale(name)["settings"]
            assert settings["langZhCN"] == "简体中文", name
            assert settings["langZhTW"] == "繁體中文", name

    def test_the_zh_tw_generator_keeps_that_name_and_knows_the_word_create(
        self,
    ) -> None:
        generator = _script("gen_zhtw_from_zhcn")
        assert generator._convert_value("简体中文") == "简体中文"
        assert "简体中文" not in generator.PHRASE_MAP
        assert generator._convert_value("页面已创建") == "頁面已建立"
        assert "创" not in generator._convert_value("创")

    def test_discard_says_what_the_button_does(self) -> None:
        words = {"en": "Discard", "zh-CN": "丢弃", "zh-TW": "丟棄"}
        for name, word in words.items():
            assert _locale(name)["page"]["unsentText"]["dismiss"] == word, name
            assert _leaf(_panel_locale(name), "unsentText.dismiss") == word, name
        script = _read(PACKAGE / "static" / "js" / "multi_task.js")
        body = script.split("function dismissUnsentText() {", 1)[1].split("\n}", 1)[0]
        assert 'unsentText = "";' in body

    def test_zh_tw_uses_one_word_for_a_network_request(self) -> None:
        for path in (
            PACKAGE / "static" / "locales" / "zh-TW.json",
            VSCODE / "locales" / "zh-TW.json",
        ):
            assert "要求逾時" not in _read(path), path.name

    def test_the_settings_text_of_the_extension_uses_plain_words(self) -> None:
        for name in ("zh-cn", "zh-tw"):
            text = _read(VSCODE / f"package.nls.{name}.json")
            assert "benchmark" not in text, name
        assert "偽本機化" not in _read(VSCODE / "package.nls.zh-tw.json")


class TestTheSystemRouteTexts:
    FILE = ROUTES / "system.py"

    def _routes(self) -> list[tuple[str, str, set[str]]]:
        """``(function, path, access checks the function calls)`` of every route."""
        rows: list[tuple[str, str, set[str]]] = []
        for node in ast.walk(ast.parse(_read(self.FILE))):
            if not isinstance(node, ast.FunctionDef):
                continue
            for decorator in node.decorator_list:
                if (
                    isinstance(decorator, ast.Call)
                    and isinstance(decorator.func, ast.Attribute)
                    and decorator.func.attr == "route"
                    and decorator.args
                    and isinstance(decorator.args[0], ast.Constant)
                ):
                    checks = {
                        call.func.id
                        for call in ast.walk(node)
                        if isinstance(call, ast.Call)
                        and isinstance(call.func, ast.Name)
                        and call.func.id in {"_is_authorized", "_is_loopback_request"}
                    }
                    rows.append((node.name, str(decorator.args[0].value), checks))
        return rows

    def test_the_module_docstring_names_the_gated_routes_and_the_open_ones(
        self,
    ) -> None:
        rows = self._routes()
        gated = {name for name, _, checks in rows if "_is_authorized" in checks}
        loopback_only = {
            path for _, path, checks in rows if "_is_loopback_request" in checks
        }
        assert gated == {
            "open_config_file",
            "open_config_file_info",
            "system_log_level_post",
            # open to every visitor, but three of its fields tell about this computer
            "system_health",
        }
        assert loopback_only == {
            "/api/system/rotate-api-token",
            "/api/system/api-token-info",
        }
        doc = _flat(ast.get_docstring(ast.parse(_read(self.FILE))) or "")
        assert "打开配置文件及其 info、改日志级别" in doc
        assert "log-level 的 GET" in doc
        for field in ("config_file_path", "web_ui_env_overrides", "build"):
            assert field in doc, field
        open_names = {
            path.rsplit("/", 1)[1]
            for name, path, checks in rows
            if not checks and name != "system_log_level_get"
        }
        for word in open_names:
            assert word in doc, word

    def test_a_limit_outside_one_to_the_buffer_size_falls_back_to_fifty(
        self, client
    ) -> None:
        import logging

        from ai_intervention_agent import enhanced_logging

        enhanced_logging.clear_recent_logs()
        try:
            for index in range(120):
                enhanced_logging._record_to_ring(
                    logging.WARNING, "texts", f"entry {index}"
                )
            counts = {
                raw: client.get(
                    "/api/system/recent-logs", query_string={"limit": raw}
                ).get_json()["count"]
                for raw in ("0", "-5", "999", "abc", "", "7", "200")
            }
        finally:
            enhanced_logging.clear_recent_logs()
        assert counts == {
            "0": 50,
            "-5": 50,
            "999": 50,
            "abc": 50,
            "": 50,
            "7": 7,
            "200": 120,
        }
        doc = _flat(_docstring(self.FILE, "recent_logs"))
        assert "按默认 50 处理，不会截成 200" in doc
        assert "最多 200 条，每条 message 最长 500 字符" in doc

    def test_the_health_check_counts_critical_records_as_errors(self) -> None:
        import logging

        from ai_intervention_agent import enhanced_logging

        enhanced_logging.clear_recent_logs()
        try:
            enhanced_logging._record_to_ring(logging.CRITICAL, "texts", "boom")
            enhanced_logging._record_to_ring(logging.WARNING, "texts", "careful")
            assert enhanced_logging.get_recent_error_stats(0) == (1, 2)
        finally:
            enhanced_logging.clear_recent_logs()
        doc = _flat(_docstring(self.FILE, "system_health"))
        assert "ERROR 或 CRITICAL" in doc
        assert "背压丢弃数（自进程启动累计）大于 0" in doc

    def test_the_log_level_errors_are_english_as_the_swagger_text_says(
        self, client
    ) -> None:
        spec = _swagger(self.FILE, "system_log_level_post")
        error = spec["responses"][400]["schema"]["properties"]["error"]
        assert "说明文字（英文）" in error["description"]
        for body in ({}, {"level": 5}, {"level": "LOUD"}):
            answer = client.post("/api/system/log-level", json=body)
            assert answer.status_code == 400, body
            assert answer.get_json()["error"].isascii(), body
        listed = client.post("/api/system/log-level", json={"level": "LOUD"})
        assert "'LOUD'" in listed.get_json()["error"]
        assert "DEBUG" in listed.get_json()["error"]

    def test_apply_runtime_log_level_explains_itself_in_english(self) -> None:
        from ai_intervention_agent.enhanced_logging import apply_runtime_log_level

        with pytest.raises(ValueError, match=r"^log level must be a string") as caught:
            apply_runtime_log_level(cast(Any, 7))
        assert str(caught.value).isascii()
        with pytest.raises(ValueError, match=r"is not valid; valid=") as caught:
            apply_runtime_log_level("LOUD")
        assert str(caught.value).isascii()

    def test_the_metrics_text_lists_the_families_the_route_writes(self) -> None:
        doc = _docstring(self.FILE, "system_metrics")
        render = _source_of(self.FILE, "_render_prometheus_metrics")
        for family in (
            "aiia_mcp_tool_calls_total",
            "aiia_mcp_tool_call_duration_seconds",
            "aiia_notification_send_duration_seconds",
            "aiia_sse_emit_to_deliver_ms",
        ):
            assert family in doc, family
            assert f'"{family}"' in render, family
        assert "同一份数据" not in doc
        assert "四类" not in doc

    def test_the_content_type_comment_is_in_one_language(self) -> None:
        source = _source_of(self.FILE, "system_metrics")
        assert "mimetype 时 Werkzeug" not in source
        assert "用 ``content_type`` 而不是 ``mimetype``" in source


class TestTheTaskRouteTexts:
    def test_update_answers_an_empty_list_of_boolean_defaults(self, client) -> None:
        spec = _swagger(ROUTES / "feedback.py", "update_content")
        properties = spec["responses"][200]["schema"]["properties"]
        assert properties["predefined_options_defaults"]["items"]["type"] == "boolean"
        answer = client.post("/api/update", json={"prompt": "texts"})
        assert answer.status_code == 200
        assert answer.get_json()["predefined_options_defaults"] == []

    def test_the_countdown_texts_name_the_field_of_the_other_route(self) -> None:
        for file, name in (
            (ROUTES / "feedback.py", "update_content"),
            (ROUTES / "task.py", "create_task"),
        ):
            doc = _swagger(file, name)
            body = next(item for item in doc["parameters"] if item["in"] == "body")
            text = body["schema"]["properties"]["auto_resubmit_timeout"]["description"]
            assert "同字段一致" not in text, name
            assert "的 frontend_countdown 相同" in text, name
        props = _body_properties(
            _swagger(ROUTES / "notification.py", "update_feedback_config")
        )
        assert "frontend_countdown" in props

    def test_every_documented_boolean_word_is_read_as_documented(self) -> None:
        from ai_intervention_agent.web_ui_routes.task import _parse_bool_query

        spec = _swagger(ROUTES / "task.py", "export_tasks")
        param = next(p for p in spec["parameters"] if p["name"] == "include_images")
        truthy = {"true", "1", "yes", "on"}
        falsy = {"false", "0", "no", "off"}
        assert set(param["enum"]) == truthy | falsy
        for word in sorted(truthy | falsy):
            expected = word in truthy
            assert _parse_bool_query(word.upper(), default=not expected) is expected
        assert _parse_bool_query("maybe", default=True) is True
        assert "别的值按 true 处理" in param["description"]

    def test_the_submit_text_lists_the_words_that_mean_yes(self) -> None:
        from ai_intervention_agent.web_ui_routes.task import _parse_bool_query

        spec = _swagger(ROUTES / "task.py", "submit_task_feedback")
        param = next(p for p in spec["parameters"] if p["name"] == "auto_resubmit")
        text = _flat(param["description"])
        assert "``1``、``true``、``yes``、``on``（不分大小写）" in text
        assert "省略或写成别的值等于 ``false``" in text
        for word in ("1", "true", "yes", "on"):
            assert _parse_bool_query(word, default=False) is True
        for word in ("0", "false", "no", "off", "later", ""):
            assert _parse_bool_query(word, default=False) is False

    def test_create_task_documents_the_placeholder_fields_it_may_return(
        self, client
    ) -> None:
        from ai_intervention_agent.task_constants import PLACEHOLDER_MAX_LENGTH
        from ai_intervention_agent.task_queue_singleton import get_task_queue

        task_id = "runtime-texts-placeholder"
        try:
            answer = client.post(
                "/api/tasks",
                json={
                    "task_id": task_id,
                    "prompt": "texts",
                    "feedback_placeholder": "x" * (PLACEHOLDER_MAX_LENGTH + 5),
                },
            )
            body = answer.get_json()
        finally:
            get_task_queue().remove_task(task_id)
        assert answer.status_code == 200
        spec = _swagger(ROUTES / "task.py", "create_task")
        assert set(body) == set(spec["responses"][200]["schema"]["properties"])
        assert body["placeholder_max_length"] == PLACEHOLDER_MAX_LENGTH
        assert body["placeholder_original_length"] == PLACEHOLDER_MAX_LENGTH + 5

    def test_the_freeze_text_has_no_ascii_comma_inside_the_chinese(self) -> None:
        text = _docstring(ROUTES / "task.py", "freeze_task_deadline")
        assert "错误码," not in text
        assert "已 <= 0" not in text

    def test_the_answer_helper_docstring_separates_the_old_behaviour_from_the_new(
        self,
    ) -> None:
        doc = _flat(
            ast.get_docstring(ast.parse(_read(ROUTES / "_task_answer.py"))) or ""
        )
        assert "以前表单路由用" in doc
        assert "现在表单侧两个路由共用同一条规则" in doc
        assert "400 invalid_body" in doc

    def test_the_upload_helper_writes_one_warning_per_cap_and_request(self) -> None:
        import io
        import os
        import struct
        import zlib
        from unittest.mock import MagicMock

        from werkzeug.datastructures import FileStorage

        from ai_intervention_agent.web_ui_routes import _upload_helpers as helpers

        def png() -> bytes:
            width = height = 32
            raw = b"".join(b"\x00" + os.urandom(width * 3) for _ in range(height))

            def chunk(tag: bytes, data: bytes) -> bytes:
                packed = struct.pack(">I", len(data)) + tag + data
                return packed + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)

            header = struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)
            return (
                b"\x89PNG\r\n\x1a\n"
                + chunk(b"IHDR", header)
                + chunk(b"IDAT", zlib.compress(raw))
                + chunk(b"IEND", b"")
            )

        count = helpers.MAX_IMAGES_PER_REQUEST + 4
        files = {
            f"image_{index}": FileStorage(
                io.BytesIO(png()), filename=f"a{index}.png", content_type="image/png"
            )
            for index in range(count)
        }
        logger = MagicMock()
        original = helpers.logger
        helpers.logger = logger
        try:
            images = helpers.extract_uploaded_images(
                cast(Any, SimpleNamespace(files=files))
            )
        finally:
            helpers.logger = original
        assert len(images) == helpers.MAX_IMAGES_PER_REQUEST
        assert logger.warning.call_count == 1
        doc = _flat(
            _docstring(ROUTES / "_upload_helpers.py", "extract_uploaded_images")
        )
        assert "每个请求只写一条 WARNING" in doc
        assert "按字段名" not in doc


class TestTheServerAndConfigTexts:
    def test_the_server_docstring_says_what_the_module_holds(self) -> None:
        source = _read(PACKAGE / "server.py")
        doc = ast.get_docstring(ast.parse(source)) or ""
        assert "FastMCP" in doc
        assert "server_feedback" in doc
        assert "多任务队列、通知集成" not in doc
        assert "interactive_feedback = mcp.tool(" in source
        assert "def interactive_feedback(" not in source
        assert "async def interactive_feedback(" in _read(
            PACKAGE / "server_feedback.py"
        )

    def test_the_feedback_config_docstring_names_the_keys_users_see(self) -> None:
        doc = _docstring(PACKAGE / "server_config.py", "FeedbackConfig")
        source = _source_of(PACKAGE / "server_config.py", "get_feedback_config")
        for key in ("backend_max_wait", "frontend_countdown"):
            assert key in doc, key
            assert key in source, key

    def test_the_uvx_docstring_lists_the_checks_in_the_order_the_code_runs_them(
        self,
    ) -> None:
        path = PACKAGE / "config_manager.py"
        doc = _docstring(path, "_is_uvx_mode")
        body = _source_of(path, "_is_uvx_mode")
        names = [
            "AI_INTERVENTION_AGENT_DEV_MODE",
            "AI_INTERVENTION_AGENT_USER_MODE",
            "UVX_PROJECT",
        ]
        for name in names:
            assert name in doc, name
        code_order = [body.index(f'"{name}"') for name in names]
        assert code_order == sorted(code_order)
        assert [doc.index(name) for name in names] == sorted(
            doc.index(n) for n in names
        )

    def test_the_network_security_texts_are_whole_sentences(self) -> None:
        path = PACKAGE / "config_modules" / "network_security.py"
        doc = _flat(_docstring(path, "_network_security_when_unreadable"))
        assert "“读不出来”有三种" in doc
        assert "含无效条目等不可读情形" not in doc
        source = _read(path)
        assert "文件里非表类型在" not in source
        assert "已按“读不出来”处理" in source

    def test_a_short_api_token_is_dropped_as_the_configuration_doc_says(self) -> None:
        from ai_intervention_agent.config_modules.network_security import (
            _clean_api_token,
        )

        assert _clean_api_token("x" * 15) == ""
        assert _clean_api_token("x" * 16) == "x" * 16
        zh = _read(REPO_ROOT / "docs" / "configuration.zh-CN.md")
        assert "至少 16 个字符，至多 256 个字符（更短的会被丢弃，" in zh

    def test_the_token_limits_and_cleaning_are_stated_as_the_code_does_them(
        self,
    ) -> None:
        from ai_intervention_agent.config_modules import network_security

        with mock.patch.object(network_security.logger, "warning") as warned:
            assert network_security._clean_api_token("x" * 256) == "x" * 256
            warned.assert_not_called()
            assert network_security._clean_api_token("x" * 257) == "x" * 256
            assert warned.call_count == 1
            cleaned = network_security._clean_api_token("a" * 10 + " \t" + "b" * 10)
            assert cleaned == "a" * 10 + "b" * 10
            assert warned.call_count == 2

        zh = _read(REPO_ROOT / "docs" / "configuration.zh-CN.md")
        assert "更长的只保留前 256 个字符，都记 `WARNING`）。" in zh
        assert "token 里的空白和控制字符会被去掉，同样记 `WARNING`。" in zh
        en = _read(REPO_ROOT / "docs" / "configuration.md")
        assert (
            "At least 16 and at most 256 characters (a shorter token is dropped, "
            "and a longer one is cut to its first 256 characters; each is logged "
            "as a `WARNING`). Whitespace and control characters inside the token "
            "are removed, also with a `WARNING`." in en
        )
        template = _read(REPO_ROOT / "config.toml.default")
        assert "# 长度要求：至少 16 个字符，至多 256 个字符（" in template
        assert "# token 里的空白和控制字符会被去掉，同样在日志里警告。" in template

    def test_the_legacy_alias_comment_does_not_claim_the_doc_lists_only_its_table(
        self,
    ) -> None:
        source = _read(PACKAGE / "config_utils.py")
        assert "列的就是这张表" not in source
        assert "还列了 network_security.enable_access_control" in source
        doc = _read(REPO_ROOT / "docs" / "configuration.md")
        assert "`enable_access_control` → `access_control_enabled`" in doc

    def test_the_port_in_use_message_points_to_a_section_that_exists(self) -> None:
        source = _read(PACKAGE / "service_manager.py")
        assert "troubleshooting.md#1" not in source
        assert "heat reload" not in source
        assert "详见 docs/troubleshooting.md（Web UI does not start 一节）。" in source
        assert re.search(
            r"^## 1\. Web UI does not start",
            _read(REPO_ROOT / "docs" / "troubleshooting.md"),
            re.MULTILINE,
        )

    def test_the_compatibility_fields_say_that_the_server_ignores_them(self) -> None:
        source = _read(PACKAGE / "server_feedback.py")
        assert "project context is taken from" not in source
        assert (
            "Accepted for compatibility; ignored by this server. The UI language"
            in (_flat(source).replace('" "', "").replace('"', ""))
        )

    def test_the_deprecated_launcher_says_what_it_does_with_its_arguments(
        self,
    ) -> None:
        path = PACKAGE / "server_feedback.py"
        doc = _flat(_docstring(path, "launch_feedback_ui"))
        body = _source_of(path, "launch_feedback_ui")
        assert "``task_id`` 会被忽略" in doc
        assert "task_id = server_config._generate_task_id()" in body
        assert "timeout = max(timeout, 300)" in body
        assert "至少按 300 秒算" in doc

    def test_the_request_body_and_the_zh_cn_texts_have_no_stray_spacing(self) -> None:
        text = _read(ROUTES / "_request_body.py")
        assert "CR LF /  lone CR" not in text
        assert "POST /api/submit`` answer with it" in text
        assert "promoted" not in _read(REPO_ROOT / "docs" / "workflow.zh-CN.md")


def _find_key(node: Any, key: str) -> Any:
    """The first value stored under ``key`` anywhere in a nested dict / list."""
    if isinstance(node, dict):
        if key in node:
            return node[key]
        children: list[Any] = list(node.values())
    elif isinstance(node, list):
        children = list(node)
    else:
        return None
    for child in children:
        found = _find_key(child, key)
        if found is not None:
            return found
    return None


class TestTheCountdownRangeAndTheDirectoryListTexts:
    def test_the_task_list_text_gives_the_countdown_range_as_numbers(self) -> None:
        from ai_intervention_agent.runtime_constants import (
            AUTO_RESUBMIT_TIMEOUT_MAX,
            AUTO_RESUBMIT_TIMEOUT_MIN,
        )

        spec = _swagger(ROUTES / "task.py", "get_tasks")
        field = _find_key(spec, "auto_resubmit_timeout")
        assert isinstance(field, dict)
        text = field["description"]
        assert f"[{AUTO_RESUBMIT_TIMEOUT_MIN}, {AUTO_RESUBMIT_TIMEOUT_MAX}]" in text
        assert "server_config" not in text

    def test_the_web_ui_help_gives_the_countdown_range_and_no_constant_name(
        self,
    ) -> None:
        from ai_intervention_agent.runtime_constants import (
            AUTO_RESUBMIT_TIMEOUT_MAX,
            AUTO_RESUBMIT_TIMEOUT_MIN,
        )

        done = subprocess.run(
            [sys.executable, "-m", "ai_intervention_agent.web_ui", "--help"],
            cwd=REPO_ROOT,
            capture_output=True,
            text=True,
            timeout=120,
            check=False,
        )
        assert done.returncode == 0, done.stderr
        assert done.stderr == ""
        text = _flat(done.stdout)
        assert f"[{AUTO_RESUBMIT_TIMEOUT_MIN}, {AUTO_RESUBMIT_TIMEOUT_MAX}]" in text
        assert "AUTO_RESUBMIT_TIMEOUT_MAX" not in text

    def test_the_directory_list_docstring_states_the_rules_the_code_applies(
        self,
    ) -> None:
        from ai_intervention_agent import dir_settings

        normalize = dir_settings.normalize_dir_list
        doc = _flat(normalize.__doc__ or "")
        assert "A single string counts as a list of one" in doc
        assert "MAX_PATH_LENGTH" in doc
        assert "MAX_CONFIGURED_DIRS" in doc
        assert normalize("a", ["d"]) == ["a"]
        too_long = "x" * (dir_settings.MAX_PATH_LENGTH + 1)
        assert normalize(["a", " ", 3, too_long, "n\x00"], ["d"]) == ["a"]
        many = [f"dir{i}" for i in range(dir_settings.MAX_CONFIGURED_DIRS + 5)]
        assert len(normalize(many, ["d"])) == dir_settings.MAX_CONFIGURED_DIRS
        assert normalize([], ["d"]) == []
        assert normalize(None, ["d"]) == ["d"]
        assert normalize(5, ["d"]) == ["d"]
        assert normalize(["", 3], ["d"]) == ["d"]

    def test_the_bark_url_comment_says_the_scheme_rule_once(self) -> None:
        text = _read(PACKAGE / "notification_providers.py")
        assert "协议头不区分大小写" in text
        assert "而协议头本来就不区分" not in text

    def test_the_scripts_readme_note_about_languages_is_true(self) -> None:
        readme = _read(SCRIPTS / "README.md")
        assert "以便与 docstring 一致" not in readme
        assert "多数脚本的说明" in readme
        cjk = re.compile(r"[\u4e00-\u9fff]")
        docstrings = [
            ast.get_docstring(ast.parse(_read(path))) or ""
            for path in SCRIPTS.glob("*.py")
        ]
        chinese = [text for text in docstrings if cjk.search(text)]
        # "Most" is more than half, and some scripts still have an English docstring.
        assert len(docstrings) / 2 < len(chinese) < len(docstrings)


class TestTheCountdownHasOneChineseNameAndTheChecklistMatchesThePage:
    def test_the_page_and_the_sources_call_the_countdown_auto_reply(self) -> None:
        assert "自动回复" in _locale("zh-CN")["page"]["countdown"]
        for path in (
            PACKAGE / "server.py",
            PACKAGE / "server_feedback.py",
            PACKAGE / "service_manager.py",
            SCRIPTS / "manual_test.py",
        ):
            assert "自动重调" not in _read(path), path.name

    def test_the_scripts_and_the_tool_docs_say_auto_reply_for_the_answer_too(
        self,
    ) -> None:
        # The countdown sends the answer; the page calls that "auto-reply" (自动回复).
        # Function names such as ``autoSubmitTask`` keep their names.
        for path in (
            SCRIPTS / "test_mcp_client.py",
            SCRIPTS / "manual_test.py",
            REPO_ROOT / "docs" / "mcp_tools.zh-CN.md",
            PACKAGE / "task_queue.py",
        ):
            text = _read(path)
            assert "自动提交" not in text, path.name
            assert "自动重新调用" not in text, path.name
        assert "auto-submit" not in _read(REPO_ROOT / "docs" / "mcp_tools.md")
        assert "auto-submitted" not in _read(PACKAGE / "server_feedback.py")

    def test_the_manual_checklist_describes_the_tab_and_the_ring_the_page_has(
        self,
    ) -> None:
        manual = _read(SCRIPTS / "manual_test.py")
        assert "📋 任务: xxx" not in manual
        assert "⏰ XX 秒后" not in manual
        assert "圆环" in manual
        script = _read(PACKAGE / "static" / "js" / "multi_task.js")
        assert 'textSpan.className = "task-tab-text";' in script
        assert "textSpan.title = `${task.task_id}" in script
        assert 'countdownRing.title = _t("page.countdown"' in script


class TestTheCveSeverityHelpSaysWhatTheOptionDoes:
    @staticmethod
    def _blocking(*argv: str) -> frozenset[str]:
        module = _script("check_tag_push_safety")
        with (
            mock.patch.object(module, "_check", return_value=0),
            mock.patch.object(module, "_check_cve_gate", return_value=(0, [])) as gate,
        ):
            assert module.main(["--check-cve", *argv]) == 0
        return gate.call_args.kwargs["blocking_severities"]

    def test_the_severities_that_are_listed_replace_the_default(self) -> None:
        assert self._blocking() == frozenset({"critical", "high"})
        assert self._blocking("--cve-severity", "critical") == frozenset({"critical"})
        # One option does not add to the default. The old help text said it tightens it.
        assert self._blocking("--cve-severity", "medium") == frozenset({"medium"})

    def test_three_options_add_medium_to_the_default(self) -> None:
        assert self._blocking(
            "--cve-severity",
            "critical",
            "--cve-severity",
            "high",
            "--cve-severity",
            "medium",
        ) == frozenset({"critical", "high", "medium"})

    def test_the_help_text_says_both_things(self) -> None:
        text = _read(SCRIPTS / "check_tag_push_safety.py")
        assert "传 --cve-severity medium 可加严" not in text
        assert "默认值不再生效" in text
        assert (
            "--cve-severity critical --cve-severity high --cve-severity medium" in text
        )


def _doc_of(module: ModuleType) -> str:
    return module.__doc__ or ""


class TestTheScriptsDoWhatTheirTextsSay:
    def test_the_freshness_check_names_the_unreleased_section_only_when_it_checked_it(
        self,
        tmp_path: Path,
        monkeypatch: pytest.MonkeyPatch,
        capsys: pytest.CaptureFixture[str],
    ) -> None:
        module = _script("check_changelog_freshness")
        changelog = tmp_path / "CHANGELOG.md"
        monkeypatch.setattr(module, "CHANGELOG_PATH", changelog)
        monkeypatch.setattr(module, "latest_git_tag", lambda: "v1.2.3")
        monkeypatch.setattr(sys, "argv", ["check_changelog_freshness.py"])

        changelog.write_text("## [1.2.3]\n\n### Added\n- a thing\n", encoding="utf-8")
        monkeypatch.setattr(module, "commits_since_tag", lambda tag: 0)
        assert module.main() == 0
        out = capsys.readouterr().out
        assert "没有新提交" in out
        assert "Unreleased" not in out

        changelog.write_text(
            "## [Unreleased]\n\n### Added\n- more\n\n## [1.2.3]\n\n### Added\n- a thing\n",
            encoding="utf-8",
        )
        monkeypatch.setattr(module, "commits_since_tag", lambda tag: 4)
        assert module.main() == 0
        assert "4 个提交已记在 Unreleased 段" in capsys.readouterr().out

    def test_the_ci_gate_help_lists_the_steps_and_the_node_skip_text_is_true(
        self, capsys: pytest.CaptureFixture[str]
    ) -> None:
        module = _script("ci_gate")
        with pytest.raises(SystemExit):
            module.main(["--help"])
        help_text = _flat(capsys.readouterr().out)
        for step in ("uv sync", "ruff", "ty", "i18n", "pytest", "red-team"):
            assert step in help_text, step
        assert "压缩和预压缩只检查" in help_text

        source = _read(SCRIPTS / "ci_gate.py")
        # The script reads the variable in every mode. What is true is that no workflow sets it.
        assert "CI 不会读这个变量" not in source
        assert "CI 的 workflow 不设置这个变量" in source
        for workflow in (REPO_ROOT / ".github" / "workflows").glob("*.yml"):
            assert "AIIA_SKIP_NODE_REDTEAM" not in _read(workflow), workflow.name

    def test_the_tag_push_check_names_the_remote_that_it_checks(
        self, capsys: pytest.CaptureFixture[str]
    ) -> None:
        module = _script("check_tag_push_safety")
        with (
            mock.patch.object(
                module, "_list_local_v_tags", return_value={"v1.0.0", "v1.0.1"}
            ),
            mock.patch.object(module, "_list_remote_v_tags", return_value=set()),
        ):
            assert module._check(threshold=3, remote="upstream") == 0
            out = capsys.readouterr().out
            assert "git push --follow-tags upstream main" in out
            assert "origin" not in out

            assert module._check(threshold=1, remote="upstream") == 1
            err = capsys.readouterr().err
            assert "git push upstream v1.0.0" in err
            assert "git push upstream main" in err
            assert "origin" not in err

    def test_the_perf_gate_text_says_a_missing_benchmark_fails_the_gate(self) -> None:
        module = _script("perf_gate")
        verdict = module.evaluate(
            current={},
            baseline={"import_web_ui": {"median_ms": 10.0}},
            pct_threshold=0.3,
            abs_floor_ms=5.0,
            per_bench_threshold={},
        )
        assert verdict["ok"] is False
        assert "基线里有、当前结果里没有" in _flat(_doc_of(module))

    def test_the_ts_check_lists_the_places_on_stdout_and_the_summary_on_stderr(
        self, capsys: pytest.CaptureFixture[str]
    ) -> None:
        module = _script("check_i18n_ts_no_cjk")
        violation = (module._VSCODE_ROOT / "src" / "a.ts", 3, "你好")
        with mock.patch.object(module, "collect_violations", return_value=[violation]):
            assert module.main() == 1
        captured = capsys.readouterr()
        assert "a.ts:3: hardcoded CJK string literal" in captured.out
        assert "Found 1 hardcoded CJK" in captured.err
        assert "stdout 逐行列出位置，stderr 给出汇总" in _flat(_doc_of(module))

    def test_the_json_option_of_the_shape_check_keeps_the_lines_on_stderr(
        self, tmp_path: Path, capsys: pytest.CaptureFixture[str]
    ) -> None:
        module = _script("check_i18n_locale_shape")
        locales = tmp_path / "locales"
        locales.mkdir()
        (locales / "en.json").write_text('{"a": null}', encoding="utf-8")
        assert module.main(["--locales-dir", str(locales), "--json"]) == 1
        captured = capsys.readouterr()
        assert json.loads(captured.out)
        assert captured.err.strip()

        with pytest.raises(SystemExit):
            module.main(["--help"])
        assert "The human-readable lines on stderr stay." in _flat(
            capsys.readouterr().out
        )

    def test_the_locale_parity_text_names_the_keys_that_it_skips(self) -> None:
        module = _script("check_i18n_locale_parity")
        assert module._flatten_paths({"_meta": {"a": "b"}, "x": "y"}) == {"x": "str"}
        assert "不参与比较" in _flat(_doc_of(module))
        assert "src/ai_intervention_agent/static/locales/" in _doc_of(module)

    def test_the_docs_generator_takes_only_the_format_that_it_writes(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        module = _script("generate_docs")
        monkeypatch.setattr(
            sys, "argv", ["generate_docs.py", "--format", "html", "--check"]
        )
        with pytest.raises(SystemExit) as exit_info:
            module.main()
        assert exit_info.value.code == 2

    def test_the_css_checks_do_not_claim_an_exit_code_for_read_errors(
        self, tmp_path: Path
    ) -> None:
        for name in ("check_css_quote_consistency", "check_brand_color_consistency"):
            assert "I/O 错误" not in _doc_of(_script(name)), name
        module = _script("check_brand_color_consistency")
        assert module.main(["--root", str(tmp_path / "missing")]) == 2

    def test_the_icon_check_says_what_it_checks(
        self, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
    ) -> None:
        module = _script("generate_pwa_icons")
        monkeypatch.setattr(sys, "argv", ["generate_pwa_icons.py", "--help"])
        with pytest.raises(SystemExit):
            module.main()
        help_text = _flat(capsys.readouterr().out)
        assert "缺失、尺寸不对" in help_text
        assert "半透明像素" in help_text
        assert "和源 SVG 不一致" not in help_text

    def test_the_brotli_hint_names_the_command_that_installs_it(self) -> None:
        text = _read(SCRIPTS / "precompress_static.py")
        assert "uv add brotli" not in text
        assert "run `uv sync` to install it" in text
        # Brotli is a dependency of the project, so `uv add` would only repeat it.
        assert '"brotli>=' in _read(REPO_ROOT / "pyproject.toml")

    def test_the_mcp_client_script_says_what_the_client_and_the_verbose_option_do(
        self,
    ) -> None:
        path = SCRIPTS / "test_mcp_client.py"
        text = _read(path)
        assert "简化的 MCP 客户端" not in text
        assert "简化的 Web UI 客户端" in text
        reads = [
            node
            for node in ast.walk(ast.parse(text))
            if isinstance(node, ast.Attribute)
            and node.attr == "verbose"
            and isinstance(node.ctx, ast.Load)
            and isinstance(node.value, ast.Name)
            and node.value.id == "self"
        ]
        assert not reads, "the option is read now; the help text must say what it does"
        assert "目前没有效果" in text

    def test_the_scripts_index_describes_the_scripts_it_lists(self) -> None:
        text = _flat(_read(SCRIPTS / "README.md"))
        assert "(English, signatures only)" in text
        assert "feedback workflow, parallel tasks" in text
        assert "MCP client regression" not in text


class TestTheRuntimeDocstringsThatTheCodeDidNotBack:
    def test_the_feedback_wait_says_when_it_closes_the_task(self) -> None:
        path = PACKAGE / "server_feedback.py"
        doc = _flat(_docstring(path, "wait_for_task_completion"))
        assert "_settle_unanswered_task" in doc
        assert "仍然没有，才调用 ``_close_orphan_task_best_effort``" in doc
        source = _source_of(path, "wait_for_task_completion")
        assert "await _run_to_completion(_settle_unanswered_task())" in source
        settle = _source_of(path, "_settle_unanswered_task")
        assert settle.count("_close_orphan_task_best_effort(") == 1
        assert "if result_box[0] is None:\n            await _close_orphan" in settle

    def test_the_history_snapshot_copies_the_list_and_not_the_payloads(self) -> None:
        from ai_intervention_agent.web_ui_routes.task import _SSEBus

        bus = _SSEBus()
        bus.emit("task_changed", {"task_id": "a"})
        first, second = bus.history_snapshot(), bus.history_snapshot()
        assert first is not second
        assert first[0][1] is second[0][1]
        doc = _flat(_docstring(ROUTES / "task.py", "history_snapshot"))
        assert "永远不返回内部状态引用" not in doc
        assert "列表是新的" in doc
        assert "payload 字典仍是内部那几个" in doc

    def test_the_since_filter_of_the_export_includes_the_boundary(self) -> None:
        from datetime import UTC, datetime

        from ai_intervention_agent.web_ui_routes.task import _task_modified_since

        since = datetime(2026, 1, 2, 3, 4, 5, tzinfo=UTC)
        created = SimpleNamespace(created_at=since, completed_at=None)
        finished = SimpleNamespace(
            created_at=datetime(2025, 1, 1, tzinfo=UTC), completed_at=since
        )
        older = SimpleNamespace(
            created_at=datetime(2025, 1, 1, tzinfo=UTC), completed_at=None
        )
        assert _task_modified_since(created, since)
        assert _task_modified_since(finished, since)
        assert not _task_modified_since(older, since)
        source = _read(ROUTES / "task.py")
        assert "晚于" not in source
        assert "不早于此 ISO 8601 时间戳（含这一刻）" in source

    def test_the_language_route_says_that_an_unsupported_language_is_a_400(
        self, client
    ) -> None:
        doc = _flat(_docstring(PACKAGE / "web_ui.py", "update_language"))
        assert "``language`` 不在支持的取值里时也是 400" in doc
        response = client.post("/api/update-language", json={"language": "xx"})
        assert response.status_code == 400
        assert "error" not in response.get_json()


def _workflow(name: str) -> dict[str, Any]:
    return cast("dict[str, Any]", yaml.safe_load(_read(WORKFLOWS / name)))


def _triggers(name: str) -> dict[str, Any]:
    """The ``on:`` block of a workflow (PyYAML reads the key ``on`` as ``True``)."""
    data = cast("dict[Any, Any]", yaml.safe_load(_read(WORKFLOWS / name)))
    return cast("dict[str, Any]", data.get("on", data.get(True)))


class TestTheContributorAndExtensionTextsThatTheCodeDidNotBack:
    def test_contributing_lists_the_checks_the_way_the_workflows_start_them(
        self,
    ) -> None:
        tests_on = _triggers("test.yml")["pull_request"]
        assert tests_on["paths-ignore"] == [".github/ISSUE_TEMPLATE/**", "LICENSE"]
        codeql_ignore = _triggers("codeql.yml")["pull_request"]["paths-ignore"]
        for ignored in ("**/*.md", "docs/**", ".github/**", "LICENSE"):
            assert ignored in codeql_ignore
        vscode_paths = _triggers("vscode.yml")["pull_request"]["paths"]
        for watched in (
            "packages/vscode/**",
            "scripts/package_vscode_vsix.mjs",
            "scripts/run_vscode_host_tests.mjs",
            "package.json",
            "package-lock.json",
        ):
            assert watched in vscode_paths
        lint_paths = _triggers("actionlint.yml")["pull_request"]["paths"]
        assert ".github/workflows/**" in lint_paths
        review = _triggers("dependency-review.yml")["pull_request"]
        assert "paths" not in review
        assert "paths-ignore" not in review
        assert "pull_request" not in _triggers("scorecard.yml")

        names = {
            "tests": _workflow("test.yml")["name"],
            "review": _workflow("dependency-review.yml")["name"],
            "codeql": _workflow("codeql.yml")["name"],
            "vscode": _workflow("vscode.yml")["name"],
            "lint": _workflow("actionlint.yml")["name"],
            "scorecard": _workflow("scorecard.yml")["name"],
        }
        for page in ("CONTRIBUTING.md", "CONTRIBUTING.zh-CN.md"):
            text = _read(REPO_ROOT / ".github" / page)
            for name in names.values():
                assert f"`{name}`" in text, (page, name)
            assert f"(`Tests`, `{names['vscode']}`, `CodeQL`" not in text
        en = _read(REPO_ROOT / ".github" / "CONTRIBUTING.md")
        assert "`OSSF Scorecard` runs on `main`, not on PRs." in en
        assert "- `Dependency Review`: every PR\n" in en
        assert (
            "- `Tests`: every PR, unless it changes only issue templates or `LICENSE`\n"
            in en
        )
        assert (
            "- `CodeQL`: every PR, unless it changes only Markdown, `docs/`, locale files,"
            " `.github/` or `LICENSE`\n"
        ) in en
        assert (
            f"- `{names['vscode']}`: when you change `packages/vscode/`,"
            " the two VS Code scripts in `scripts/`, `package.json` or `package-lock.json`\n"
        ) in en
        assert "- `Workflow Lint`: when you change `.github/workflows/`\n" in en
        zh = _read(REPO_ROOT / ".github" / "CONTRIBUTING.zh-CN.md")
        assert "`OSSF Scorecard` 只在 `main` 上跑，不在 PR 上跑。" in zh
        assert "- `Dependency Review`：每个 PR 都跑\n" in zh
        assert "- `Tests`：每个 PR 都跑，除非 PR 只改了 issue 模板或 `LICENSE`\n" in zh
        assert (
            "除非 PR 只改了 Markdown、`docs/`、locale 文件、`.github/` 或 `LICENSE`"
            in zh
        )
        assert (
            f"- `{names['vscode']}`：你改了 `packages/vscode/`、`scripts/` 里的两个 VS Code 脚本、"
            "`package.json` 或 `package-lock.json` 时才跑\n"
        ) in zh
        assert "- `Workflow Lint`：你改了 `.github/workflows/` 时才跑\n" in zh

    def test_the_ci_gate_steps_name_what_the_gate_runs(self) -> None:
        gate = _read(SCRIPTS / "ci_gate.py")
        assert "check_i18n_locale_parity.py" in gate
        assert 'label="docs/api/ (English)"' in gate
        for workflow in ("test.yml", "release.yml"):
            steps = [
                step
                for job in _workflow(workflow)["jobs"].values()
                for step in job.get("steps", [])
                if "scripts/ci_gate.py" in step.get("run", "")
            ]
            assert steps, workflow
            for step in steps:
                for word in ("ruff", "ty", "i18n", "API 文档", "pytest", "minify"):
                    assert word in step["name"], (workflow, step["name"], word)
                # The gate also runs the precompress step and the i18n red team.
                assert step["name"].endswith(" 等）"), step["name"]

    def test_the_retain_context_setting_is_read_at_start_up_and_the_texts_say_so(
        self,
    ) -> None:
        source = _read(VSCODE / "extension.ts")
        # One definition and one call in ``activate``. No handler reacts to the setting.
        assert source.count("getRetainWebviewContextWhenHidden(") == 2
        assert source.count("affectsConfiguration(") == 1
        assert 'affectsConfiguration("ai-intervention-agent.serverUrl")' in source
        hints = {
            "package.nls.json": "reload the window",
            "package.nls.zh-cn.json": "重新加载窗口",
            "package.nls.zh-tw.json": "重新載入視窗",
        }
        for name, hint in hints.items():
            nls = json.loads(_read(VSCODE / name))
            for kind in ("description", "markdownDescription"):
                text = nls[f"config.webview.retainContextWhenHidden.{kind}"]
                assert hint in text.lower(), (name, kind)
        assert "Reload the window after you change it." in _read(VSCODE / "README.md")
        assert "改动后需重新加载窗口" in _read(VSCODE / "README.zh-CN.md")

    def test_the_image_batch_comment_quotes_the_text_the_page_shows(self) -> None:
        locale = json.loads(_read(PACKAGE / "static" / "locales" / "en.json"))
        shown = (
            locale["status"]["batchComplete"]
            .replace("{{total}}", "5")
            .replace("{{successful}}", "0")
        )
        assert shown == "Processed 5 files, 0 succeeded"
        source = _read(PACKAGE / "static" / "js" / "image-upload.js")
        flat = re.sub(r"\s*\n\s*//\s*", " ", source)
        assert f'the count alone said "{shown}"' in flat
        assert '"0/5"' not in source

    def test_the_debug_key_writes_the_bark_error_at_once_and_the_texts_say_so(
        self,
    ) -> None:
        from ai_intervention_agent.notification_manager import (
            NotificationConfig,
            NotificationEvent,
            NotificationTrigger,
        )
        from ai_intervention_agent.notification_providers import (
            BarkNotificationProvider,
        )

        config = NotificationConfig()
        config.bark_enabled = True
        config.bark_url = "https://api.day.app/push"
        config.bark_device_key = "test_key"
        config.bark_action = "none"
        provider = BarkNotificationProvider(config)
        failure = mock.MagicMock(status_code=400, text="bad")
        failure.json.return_value = {"code": 400, "message": "bad"}

        def fail_once() -> dict[str, Any]:
            event = NotificationEvent(
                id="debug-key",
                title="T",
                message="M",
                trigger=NotificationTrigger.IMMEDIATE,
                metadata={},
            )
            with mock.patch(
                "ai_intervention_agent.notification_providers.httpx.Client.post",
                return_value=failure,
            ):
                assert provider.send(event) is False
            return event.metadata

        config.debug = False
        assert "bark_error" not in fail_once()
        config.debug = True  # no new provider, no restart
        assert fail_once()["bark_error"]["status_code"] == 400
        template = _read(REPO_ROOT / "config.toml.default")
        assert "read once at start, restart to apply." in template
        assert "a failed Bark push also puts the error detail" in template
        assert "with no restart needed" in template
        guide = _read(REPO_ROOT / "docs" / "configuration.md")
        assert "a failed Bark push also writes the error detail" in guide
        guide_zh = _read(REPO_ROOT / "docs" / "configuration.zh-CN.md")
        assert (
            "Bark 发送失败还会把错误详情写进事件的 metadata，这一条不用重启" in guide_zh
        )


class TestTheMetaTextsThatTheCodeDidNotBack:
    def test_mdns_true_on_a_loopback_bind_publishes_nothing_and_the_texts_say_so(
        self,
    ) -> None:
        from ai_intervention_agent import server_config, web_ui_mdns

        class Host(web_ui_mdns.MdnsMixin):
            def __init__(self) -> None:
                self.host = "127.0.0.1"
                self.port = 8080
                self._mdns_zeroconf = None

            def _get_mdns_config(self) -> dict[str, Any]:
                return {"enabled": True}

        host = Host()
        with mock.patch.object(web_ui_mdns.logger, "warning") as warning:
            host._start_mdns_if_needed()
        assert host._mdns_zeroconf is None
        assert "回环地址" in warning.call_args.args[0]

        sections = {
            "web_ui": {"port": 8080, "external_base_url": ""},
            "mdns": {"enabled": True, "hostname": "ai.local"},
            "network_security": {"bind_interface": "127.0.0.1"},
        }
        config = SimpleNamespace(get_section=lambda name: sections[name])
        with mock.patch.object(server_config, "get_config", return_value=config):
            assert server_config.resolve_external_base_url() == "http://ai.local:8080"

        guide = _read(REPO_ROOT / "docs" / "configuration.md")
        assert "on a loopback `bind_interface` nothing is published" in guide
        assert "`enabled = true` does not publish on a loopback bind either" in guide
        assert "once mDNS publishes, a browser on the LAN can open" in guide
        guide_zh = _read(REPO_ROOT / "docs" / "configuration.zh-CN.md")
        assert "`bind_interface` 是回环地址时仍不发布，只记一条警告" in guide_zh
        assert "`enabled = true` 在回环地址上也不发布：程序记一条警告并跳过" in guide_zh
        assert "发布后，局域网里的浏览器可访问" in guide_zh
        template = _read(REPO_ROOT / "config.toml.default")
        assert (
            "on a loopback bind nothing is published and a warning is logged"
            in template
        )
        assert "Once mDNS publishes, a browser on the LAN can open" in template

    def test_mobile_optimized_is_described_as_the_inert_key_that_it_is(self) -> None:
        source = _read(ROUTES / "notification.py")
        assert "移动端界面优化" not in source
        assert source.count("只为旧配置保留，没有任何作用") == 2
        script = _read(PACKAGE / "static" / "js" / "notification-manager.js")
        assert script.count("mobileOptimized") == 1  # the default value only

    def test_the_architecture_diagram_sends_the_sse_event_before_the_notification(
        self,
    ) -> None:
        # ``add_task`` emits the event while it adds the task; the MCP server notifies after the 200.
        queue = _source_of(PACKAGE / "task_queue.py", "add_task")
        assert queue.index("_trigger_status_change(") < queue.index("return True")
        feedback = _read(PACKAGE / "server_feedback.py")
        assert feedback.index('"task.notified"') < feedback.index(
            "_dispatch_new_task_notification,"
        )
        pages = {
            "architecture.md": (
                "    AIIA->>UI: SSE task_changed (new task)\n",
                "    MCP->>Human: System notification and Bark push",
                "Web UI subprocess<br/>(Flask + SSE)",
            ),
            "architecture.zh-CN.md": (
                "    AIIA->>UI: SSE task_changed（新任务）\n",
                "    MCP->>Human: 系统通知和 Bark 推送",
                "Web UI 子进程<br/>(Flask + SSE)",
            ),
        }
        for name, (sse, notify, label) in pages.items():
            page = _read(REPO_ROOT / "docs" / name)
            assert page.index("MCP->>AIIA: POST /api/tasks") < page.index(sse), name
            assert page.index(sse) < page.index(notify), name
            assert f"participant AIIA as {label}" in page, name
            assert "AIIA backend<br/>(Flask + SSE)" not in page, name
            assert "AIIA 后端<br/>(Flask + SSE)" not in page, name

    def test_the_pull_request_templates_name_the_contributing_files_that_exist(
        self,
    ) -> None:
        github = REPO_ROOT / ".github"
        for template, guide in (
            ("PULL_REQUEST_TEMPLATE.md", "CONTRIBUTING.md"),
            ("PULL_REQUEST_TEMPLATE.zh-CN.md", "CONTRIBUTING.zh-CN.md"),
        ):
            assert (github / guide).is_file()
            assert not (REPO_ROOT / guide).exists()
            assert f".github/{guide}" in _read(github / template), template

    def test_the_root_package_names_no_entry_file_that_is_missing(self) -> None:
        package = json.loads(_read(REPO_ROOT / "package.json"))
        assert package["private"] is True
        if "main" in package:
            assert (REPO_ROOT / package["main"]).is_file()

    def test_the_sdist_comment_matches_what_the_sdist_includes(self) -> None:
        import tomllib

        raw = _read(REPO_ROOT / "pyproject.toml")
        config = tomllib.loads(raw)
        include = config["tool"]["hatch"]["build"]["targets"]["sdist"]["include"]
        assert include == [
            "/src/ai_intervention_agent",
            "/config.toml.default",
            "/README.md",
            "/LICENSE",
        ]
        assert not (REPO_ROOT / "templates").exists()
        assert "仓库根的 templates/static/sounds/icons/config 模板" not in raw
        assert "整个 ``src/ai_intervention_agent``" in raw

    def test_security_names_the_heading_of_the_extension_readme(self) -> None:
        pages = {
            "SECURITY.md": (
                "README.md",
                "AppleScript executor (macOS only) · security model",
            ),
            "SECURITY.zh-CN.md": (
                "README.zh-CN.md",
                "AppleScript executor（仅 macOS）· 安全模型",
            ),
        }
        for security, (readme, heading) in pages.items():
            assert f"## {heading}\n" in _read(VSCODE / readme), readme
            assert f"**{heading}**" in _read(REPO_ROOT / ".github" / security), security

    def test_the_theme_comment_names_both_attributes_that_the_language_switch_rewrites(
        self,
    ) -> None:
        page = _read(PACKAGE / "templates" / "web_ui.html")
        button = page[page.index('id="theme-toggle-btn"') :].split(">", 1)[0]
        assert 'data-i18n-title="page.themeToggle"' in button
        assert 'data-i18n-aria-label="page.themeToggle"' in button
        i18n = _read(PACKAGE / "static" / "js" / "i18n.js")
        assert "data-i18n-title" in i18n
        assert "data-i18n-aria-label" in i18n
        theme = _read(PACKAGE / "static" / "js" / "theme.js")
        assert "button.setAttribute('aria-label', label)" in theme
        assert "button.setAttribute('title', label)" in theme
        flat = re.sub(r"\s*\n\s*//\s*", " ", theme)
        assert (
            "The label and the title of the button say which theme setting is on"
            in flat
        )
        assert "``data-i18n-title`` and ``data-i18n-aria-label``" in flat
        assert "writes that over both on every language switch" in flat

    def test_the_coverage_comment_names_the_threshold_that_it_sits_above(self) -> None:
        import tomllib

        raw = _read(REPO_ROOT / "pyproject.toml")
        floor = tomllib.loads(raw)["tool"]["coverage"]["report"]["fail_under"]
        lines = raw.splitlines()
        at = lines.index(f"fail_under = {floor}")
        comment = "\n".join(lines[at - 3 : at])
        # Change the threshold and you change this comment as well.
        assert f"红线 {floor} 是 v1.5.22 定的" in comment
        assert "当前实测" not in raw

    def test_the_hostname_conflict_hint_gives_an_example_name_that_a_host_can_use(
        self,
    ) -> None:
        source = _read(PACKAGE / "web_ui_mdns.py")
        assert "（例如 ai-mymac.local）" in source
        assert "你的机器名" not in source
        guide_zh = _read(REPO_ROOT / "docs" / "configuration.zh-CN.md")
        assert "`hostname` 冲突时，启动日志会记一条错误" in guide_zh
        assert "**冲突策略**" not in guide_zh


class TestTheCompatibilityFieldTexts:
    """The tool ignores ten fields and says so in one debug line."""

    IGNORED = (
        "project_directory",
        "submit_button_text",
        "timeout",
        "timeout_seconds",
        "feedback_type",
        "priority",
        "language",
        "tags",
        "user_id",
        "task_id",
    )

    def _debug_lines(self, **given: Any) -> list[str]:
        """Call the tool with a message it refuses, so only the first lines run."""
        from fastmcp.exceptions import ToolError

        from ai_intervention_agent import server_feedback

        fields: dict[str, Any] = dict.fromkeys(self.IGNORED)
        fields.update(given)
        refused: Any = 123
        with mock.patch.object(server_feedback, "logger") as fake_logger:
            with pytest.raises(ToolError):
                asyncio.run(
                    server_feedback.interactive_feedback(refused, None, **fields)
                )
        return [str(call.args[0]) for call in fake_logger.debug.call_args_list]

    def test_a_field_that_came_in_gets_one_debug_line_that_names_it(self) -> None:
        for name in self.IGNORED:
            lines = self._debug_lines(**{name: "x"})
            assert len(lines) == 1, f"{name}: expected one debug line, got {lines}"
            assert f"['{name}']" in lines[0], f"{name}: the line does not name it"

    def test_no_field_means_no_debug_line(self) -> None:
        assert self._debug_lines() == []

    def test_the_timeout_texts_say_so(self) -> None:
        from ai_intervention_agent import server_feedback

        params = inspect.signature(server_feedback.interactive_feedback).parameters
        timeout = _flat(params["timeout"].default.description)
        alias = _flat(params["timeout_seconds"].default.description)
        assert "uses its own configured backend timeout" in timeout
        assert "ignores both fields" in alias
        assert "logs one debug line when you pass either of them" in alias


class TestThePageScriptComments:
    STATIC = PACKAGE / "static"

    def test_the_countdown_comment_quotes_the_tooltip_that_the_page_shows(self) -> None:
        """A comment that quotes a tooltip quotes the words of ``en.json``, not older ones."""
        en = json.loads(_read(self.STATIC / "locales" / "en.json"))
        tooltip = en["page"]["countdown"]
        match = re.search(r"#s (until [^}]+)\}", tooltip)
        assert match, f"the tooltip text has a new shape: {tooltip!r}"
        words = match.group(1)
        script = _read(self.STATIC / "js" / "multi_task.js")
        start = script.index("a task whose countdown is off")
        comment = script[start : script.index("const countdownIsOff", start)]
        assert f'"0s\n  // {words}"' in comment, comment
        assert "auto-resubmit" not in comment


class _FallbackScan(HTMLParser):
    """Collect every English fallback that a template holds next to a ``data-i18n*`` key.

    A ``data-i18n`` element counts when it has text and no child element; the
    ``data-i18n-title``, ``-placeholder``, ``-alt``, ``-aria-label`` and ``-value``
    attributes count when the matching attribute is there.
    """

    ATTRIBUTES = {
        "data-i18n-title": "title",
        "data-i18n-placeholder": "placeholder",
        "data-i18n-alt": "alt",
        "data-i18n-aria-label": "aria-label",
        "data-i18n-value": "value",
    }
    VOID = frozenset(
        {
            "area",
            "base",
            "br",
            "col",
            "embed",
            "hr",
            "img",
            "input",
            "link",
            "meta",
            "source",
            "track",
            "wbr",
        }
    )

    def __init__(self) -> None:
        super().__init__(convert_charrefs=True)
        self.found: list[tuple[int, str, str, str]] = []
        self._open: list[dict[str, Any]] = []

    def handle_starttag(self, tag: str, attrs: list[tuple[str, str | None]]) -> None:
        values = {name: value or "" for name, value in attrs}
        line = self.getpos()[0]
        for name, target in self.ATTRIBUTES.items():
            if name in values and target in values:
                self.found.append((line, name, values[name], values[target]))
        if self._open:
            self._open[-1]["has_child"] = True
        if tag in self.VOID:
            return
        self._open.append(
            {
                "tag": tag,
                "key": values.get("data-i18n"),
                "line": line,
                "text": [],
                "has_child": False,
            }
        )

    def handle_data(self, data: str) -> None:
        if self._open:
            self._open[-1]["text"].append(data)

    def handle_endtag(self, tag: str) -> None:
        while self._open:
            element = self._open.pop()
            if element["tag"] == tag:
                if element["key"] and not element["has_child"]:
                    self.found.append(
                        (
                            element["line"],
                            "data-i18n",
                            element["key"],
                            "".join(element["text"]),
                        )
                    )
                return


class TestThePageFallbackTexts:
    """Until the script loads the locale, the page shows the English text in its HTML.

    The script then replaces that text with the words of the locale. When the two
    differ, the page changes its words as it loads, and a reader sees the older ones
    when the script does not run.
    """

    TEMPLATE = PACKAGE / "templates" / "web_ui.html"
    EN = PACKAGE / "static" / "locales" / "en.json"

    @staticmethod
    def _words(data: Any, key: str) -> str | None:
        for part in key.split("."):
            if not isinstance(data, dict) or part not in data:
                return None
            data = data[part]
        return data if isinstance(data, str) else None

    def _compared(self) -> tuple[int, list[str]]:
        scan = _FallbackScan()
        scan.feed(_read(self.TEMPLATE))
        en = json.loads(_read(self.EN))
        compared = 0
        differ: list[str] = []
        for line, kind, key, fallback in scan.found:
            words = self._words(en, key)
            # A key that en.json lacks is the business of the used-keys test. A value
            # with ``{`` takes a parameter that only the script knows. A value with
            # a character beyond ASCII is a language name: the CJK gate keeps those
            # out of the template.
            if words is None or "{" in words or not words.isascii():
                continue
            compared += 1
            if " ".join(fallback.split()) != " ".join(words.split()):
                differ.append(
                    f"line {line}: {kind}={key}: the page says {fallback!r}, "
                    f"en.json says {words!r}"
                )
        return compared, differ

    def test_every_fallback_is_the_english_text_of_its_key(self) -> None:
        compared, differ = self._compared()
        assert not differ, "\n".join(differ)
        assert compared > 130, f"the scan found only {compared} fallbacks"


class TestTheManualTestVerdicts:
    """When ``manual_test.py`` prints that a check failed, its verdict says failed too."""

    def _parallel_verdict(self, monkeypatch: pytest.MonkeyPatch, launch: Any) -> bool:
        from ai_intervention_agent import server

        with mock.patch.object(sys, "path", list(sys.path)):
            module = _script("manual_test")
        monkeypatch.setattr(server, "launch_feedback_ui", launch)
        monkeypatch.setattr(
            module, "time", SimpleNamespace(sleep=lambda _seconds: None)
        )
        monkeypatch.setattr(module.TestConfig, "PARALLEL_THREAD_JOIN_TIMEOUT", 30)
        return bool(module.test_parallel_tasks())

    def test_tasks_that_never_finish_fail_the_parallel_check(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        def never_answered(**_given: Any) -> None:
            return None

        assert self._parallel_verdict(monkeypatch, never_answered) is False

    def test_tasks_that_finish_pass_the_parallel_check(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        def answered(**_given: Any) -> dict[str, Any]:
            return {"selected_options": ["done"]}

        assert self._parallel_verdict(monkeypatch, answered) is True


class TestTheFollowUpRowLabelsOfTheChineseLocales:
    """A row label says what the row is, as the English label does: an auto-reply."""

    AUTO_REPLY = {"zh-CN": "自动回复", "zh-TW": "自動回覆"}
    ROW_KEYS = ("followupRound", "followupMoveUp", "followupMoveDown", "followupRemove")

    def test_the_follow_up_row_labels_say_auto_reply(self) -> None:
        for language, word in self.AUTO_REPLY.items():
            places = {
                "page": _locale(language)["settings"],
                "panel": _panel_locale(language)["settings"]["feedback"],
            }
            for where, texts in places.items():
                for key in self.ROW_KEYS:
                    text = texts[key]
                    assert word in text, f"{language} {where} {key}: {text!r}"
                    assert "{{number}}" in text, f"{language} {where} {key}: {text!r}"
