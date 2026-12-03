"""Docstrings, comments, and Swagger texts of the runtime code say what the code does.

A third read of the source found texts that the code did not back. A 409 that also
answers an oversized prompt. A claim that CSS and JavaScript files need a CSP nonce.
Enum docstrings that listed values the manager never reads. A lock class that the
config manager re-exports but does not use. Each test reads the fact from the code
and checks that the text agrees with it.

The Rust cutover removed the Python code that this file tested. Only the checks of scripts, locales, docs and the VS Code bundles stay. The record is docs/rust-rewrite/cutover/tests-done-b.tsv.
"""

from __future__ import annotations

import ast
import importlib.util
import json
import re
import sys
from html.parser import HTMLParser
from pathlib import Path
from types import ModuleType
from typing import Any, cast
from unittest import mock

import pytest
import yaml

REPO_ROOT = Path(__file__).resolve().parent.parent
PACKAGE = REPO_ROOT / "src" / "ai_intervention_agent"
SCRIPTS = REPO_ROOT / "scripts"
VSCODE = REPO_ROOT / "packages" / "vscode"
WORKFLOWS = REPO_ROOT / ".github" / "workflows"


def _read(path: Path) -> str:
    return path.read_text(encoding="utf-8")


def _flat(text: str) -> str:
    """The text with every run of white space (line breaks included) as one space."""
    return " ".join(text.split())


def _script(name: str) -> ModuleType:
    spec = importlib.util.spec_from_file_location(
        f"_runtime_texts_{name}", SCRIPTS / f"{name}.py"
    )
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    return module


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


class TestTheScriptTexts:
    def test_the_brand_colour_check_scans_the_package_css_only(self) -> None:
        module = _script("check_brand_color_consistency")
        assert module.DEFAULT_ROOT == "src/ai_intervention_agent/static/css"
        assert "`src/ai_intervention_agent/static/css/`" in _read(SCRIPTS / "README.md")
        assert (REPO_ROOT / "packages" / "vscode" / "webview.css").exists()
        assert not (REPO_ROOT / module.DEFAULT_ROOT / "webview.css").exists()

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


class TestTheLocaleTexts:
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


class TestTheCountdownRangeAndTheDirectoryListTexts:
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

    def test_the_scripts_index_describes_the_scripts_it_lists(self) -> None:
        # manual_test.py and test_mcp_client.py left with the Python product.
        # Their lines in the index left with them.
        text = _flat(_read(SCRIPTS / "README.md"))
        assert "(English, signatures only)" not in text
        assert "feedback workflow, parallel tasks" not in text
        assert "MCP client regression" not in text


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


class TestTheMetaTextsThatTheCodeDidNotBack:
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
