"""``t()`` call site 与 locale 的 param 签名一致性 pytest 镜像。

对应 ``scripts/check_i18n_param_signatures.py``：``.github/workflows/test.yml`` 的
``tools`` 作业以 ``--strict`` 运行脚本，本文件以 strict 模式挂在 pytest，
让合并前回归。Rust 一侧的调用识别（内联数组、``insert`` 过的变量、结构体字段、
哪些情况跳过）也在这里锁住。

双轨拆分意图：脚本是 dev-facing 工具（本地跑、彩色报告），pytest
锁合约防 CI 回归。另外合成输入直接喂 parser，给扫描器自身兜底。
"""

from __future__ import annotations

import importlib.util
import sys
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parent.parent
SCRIPT = ROOT / "scripts" / "check_i18n_param_signatures.py"


def _load_script_module():
    """按模块加载脚本（脚本里全是纯函数，直接 importlib 即可）。"""
    spec = importlib.util.spec_from_file_location("_chk_param", SCRIPT)
    assert spec is not None and spec.loader is not None
    mod = importlib.util.module_from_spec(spec)
    sys.modules["_chk_param"] = mod
    spec.loader.exec_module(mod)
    return mod


CHK = _load_script_module()


class TestPlaceholderExtraction:
    """锁占位符正则行为，防止改动缩放识别集合。"""

    def test_mustache_only(self) -> None:
        assert CHK._placeholders_in("Hello {{name}}!") == {"name"}
        assert CHK._placeholders_in("{{a}} and {{b}}") == {"a", "b"}

    def test_icu_plural_head(self) -> None:
        value = "{count, plural, one {1 item} other {# items}}"
        assert CHK._placeholders_in(value) == {"count"}

    def test_icu_select_head(self) -> None:
        value = "{gender, select, male {he} female {she} other {they}}"
        assert CHK._placeholders_in(value) == {"gender"}

    def test_icu_nested_with_mustache(self) -> None:
        # Mixed: ICU head arg + nested Mustache.
        value = "{count, plural, one {1 {{fruit}}} other {# {{fruit}}s}}"
        assert CHK._placeholders_in(value) == {"count", "fruit"}

    def test_bare_single_brace_is_not_a_placeholder(self) -> None:
        # Runtime i18n doesn't substitute `{name}`; only `{{name}}`
        # and ICU heads. The scanner also ignores bare braces to
        # stay honest.
        assert CHK._placeholders_in("File {foo}") == set()

    def test_icu_hash_is_not_a_placeholder(self) -> None:
        # ICU's `#` is implicit (plural count), not a named param.
        assert CHK._placeholders_in("{n, plural, one {#} other {# items}}") == {"n"}

    def test_empty_or_plain(self) -> None:
        assert CHK._placeholders_in("") == set()
        assert CHK._placeholders_in("no braces here") == set()

    def test_non_word_start_rejected(self) -> None:
        # `{ 123 }` or `{ !foo }` should not be treated as a named param.
        assert CHK._placeholders_in("{{123}}") == set()
        assert CHK._placeholders_in("{!bad, plural, one {} other {}}") == set()


class TestParamExtraction:
    """对真实源码里见过的对象字面量形状跑 parser。"""

    def test_shorthand_names(self) -> None:
        # `{ a, b, c }`
        assert CHK._extract_param_names("{ a, b, c }") == {"a", "b", "c"}

    def test_explicit_values(self) -> None:
        assert CHK._extract_param_names("{ a: 1, b: 'x' }") == {"a", "b"}

    def test_function_call_values(self) -> None:
        # Nested commas inside the call should not split the top-level
        # property list.
        assert CHK._extract_param_names("{ name: fn(x, y), size: obj.get(a, b) }") == {
            "name",
            "size",
        }

    def test_nested_object_value(self) -> None:
        assert CHK._extract_param_names("{ a: { x: 1, y: 2 }, b: 3 }") == {"a", "b"}

    def test_string_literal_keys(self) -> None:
        assert CHK._extract_param_names("{ 'a': 1, \"b\": 2 }") == {"a", "b"}

    def test_spread_bails_out(self) -> None:
        out = CHK._extract_param_names("{ ...rest, a: 1 }")
        assert "__aiia_param_spread__" in out

    def test_computed_key_bails_out(self) -> None:
        # We can't resolve `[expr]: value` statically.
        out = CHK._extract_param_names("{ [x]: 1, b: 2 }")
        assert "__aiia_param_dynamic__" in out

    def test_empty_object(self) -> None:
        assert CHK._extract_param_names("{ }") == set()
        assert CHK._extract_param_names("{}") == set()


class TestCommentStripping:
    def test_line_comments_erased(self) -> None:
        text = "foo // t('fake.key', { a })\nbar"
        out = CHK._strip_source_comments(text)
        # Line count preserved; the commented call site vanishes.
        assert out.count("\n") == text.count("\n")
        assert "t('fake.key'" not in out

    def test_block_comments_erased(self) -> None:
        text = "x\n/* t('a.b')\n   t('c.d') */\ny"
        out = CHK._strip_source_comments(text)
        assert "t('a.b')" not in out
        assert "t('c.d')" not in out
        # Line breaks inside the block are preserved so line numbers
        # don't shift.
        assert out.count("\n") == text.count("\n")


class TestFallbackHelperIsScanned:
    """``tOrFallback`` 的一参/二参调用须纳入占位符扫描（三参带 fallback 仍不扫）。"""

    def test_one_and_two_argument_calls_are_found(self, tmp_path: Path) -> None:
        source = tmp_path / "x.js"
        source.write_text(
            "tOrFallback('a.b', { count });\n"
            "tOrFallback('c.d');\n"
            "obj.tOrFallback('e.f');\n"
            "mytOrFallback('g.h');\n",
            encoding="utf-8",
        )
        sites = CHK._iter_call_sites(source)
        assert [(key, body) for _line, key, body in sites] == [
            ("a.b", "{ count }"),
            ("c.d", None),
        ]

    def test_a_missing_param_through_the_helper_is_reported(
        self, tmp_path: Path, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        root = tmp_path
        web_locales = root / "src" / "ai_intervention_agent" / "static" / "locales"
        web_js = root / "src" / "ai_intervention_agent" / "static" / "js"
        vscode_locales = root / "packages" / "vscode" / "locales"
        web_locales.mkdir(parents=True)
        web_js.mkdir(parents=True)
        vscode_locales.mkdir(parents=True)
        (web_locales / "en.json").write_text(
            '{ "hello": "Hi {{user}}!" }', encoding="utf-8"
        )
        (vscode_locales / "en.json").write_text("{}", encoding="utf-8")
        (web_js / "notification-manager.js").write_text(
            "var y = tOrFallback('hello', { wrong: 1 });\n", encoding="utf-8"
        )
        monkeypatch.setattr(CHK, "ROOT", root)
        monkeypatch.setattr(CHK, "WEB_LOCALES_DIR", web_locales)
        monkeypatch.setattr(CHK, "WEB_JS_DIR", web_js)
        monkeypatch.setattr(
            CHK, "TEMPLATES_DIR", root / "src" / "ai_intervention_agent" / "templates"
        )
        monkeypatch.setattr(CHK, "VSCODE_LOCALES_DIR", vscode_locales)
        monkeypatch.setattr(CHK, "VSCODE_PKG_DIR", root / "packages" / "vscode")
        issues = CHK.scan()["web"]
        assert {it["key"] for it in issues} == {"hello"}
        assert ("wrong",) in {tuple(it["extra"]) for it in issues if it["extra"]}


class TestEndToEndScan:
    """对已提交 tree 跑 live 扫描；回归即挂 CI。"""

    def test_no_mismatches_on_real_codebase(self) -> None:
        report = CHK.scan()
        all_issues = report["web"] + report["vscode"]
        assert all_issues == [], (
            "Param-signature drift found. Run "
            "`uv run python scripts/check_i18n_param_signatures.py` "
            "for a full report. Issues:\n"
            + "\n".join(
                f"  - {it['file']}:{it['line']} key={it['key']} "
                f"missing={it['missing']} extra={it['extra']}"
                for it in all_issues
            )
        )


class TestScannerResilience:
    """Feed the scanner dummy files through a tmp_path swap to
    check that the pipeline surfaces known bugs."""

    def test_detects_missing_param(
        self, tmp_path: Path, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        # Build a tiny fake tree with one t() call missing the `user`
        # param declared in the locale value.
        root = tmp_path
        web_locales = root / "src" / "ai_intervention_agent" / "static" / "locales"
        web_js = root / "src" / "ai_intervention_agent" / "static" / "js"
        vscode_locales = root / "packages" / "vscode" / "locales"
        web_locales.mkdir(parents=True)
        web_js.mkdir(parents=True)
        # monkeypatch 场景须为 Web 与 VS Code 各提供 ``en.json``，与脚本的 fail-loud 一致。
        vscode_locales.mkdir(parents=True)
        (web_locales / "en.json").write_text(
            '{ "hello": "Hi {{user}}!" }', encoding="utf-8"
        )
        (vscode_locales / "en.json").write_text("{}", encoding="utf-8")
        (web_js / "app.js").write_text(
            "var x = t('hello');\nvar y = t('hello', { wrong: 1 });\n",
            encoding="utf-8",
        )
        monkeypatch.setattr(CHK, "ROOT", root)
        monkeypatch.setattr(CHK, "WEB_LOCALES_DIR", web_locales)
        monkeypatch.setattr(CHK, "WEB_JS_DIR", web_js)
        monkeypatch.setattr(
            CHK, "TEMPLATES_DIR", root / "src" / "ai_intervention_agent" / "templates"
        )
        monkeypatch.setattr(CHK, "VSCODE_LOCALES_DIR", vscode_locales)
        monkeypatch.setattr(CHK, "VSCODE_PKG_DIR", root / "packages" / "vscode")
        report = CHK.scan()
        web_issues = report["web"]
        kinds = {it["kind"] for it in web_issues}
        keys = {it["key"] for it in web_issues}
        assert keys == {"hello"}
        assert "missing-params" in kinds or "both" in kinds
        # The second call had a stray `wrong` param → extra-params.
        extras = {tuple(it["extra"]) for it in web_issues if it["extra"]}
        assert ("wrong",) in extras

    def test_skips_dynamic_key(
        self, tmp_path: Path, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        root = tmp_path
        web_locales = root / "src" / "ai_intervention_agent" / "static" / "locales"
        web_js = root / "src" / "ai_intervention_agent" / "static" / "js"
        vscode_locales = root / "packages" / "vscode" / "locales"
        web_locales.mkdir(parents=True)
        web_js.mkdir(parents=True)
        vscode_locales.mkdir(parents=True)
        (web_locales / "en.json").write_text(
            '{ "hello": "Hi {{user}}!" }', encoding="utf-8"
        )
        (vscode_locales / "en.json").write_text("{}", encoding="utf-8")
        # Key is a variable; scanner should ignore.
        (web_js / "app.js").write_text(
            "var x = t(someKey, { user });\n", encoding="utf-8"
        )
        monkeypatch.setattr(CHK, "ROOT", root)
        monkeypatch.setattr(CHK, "WEB_LOCALES_DIR", web_locales)
        monkeypatch.setattr(CHK, "WEB_JS_DIR", web_js)
        monkeypatch.setattr(CHK, "VSCODE_LOCALES_DIR", vscode_locales)
        monkeypatch.setattr(CHK, "VSCODE_PKG_DIR", root / "packages" / "vscode")
        report = CHK.scan()
        assert report["web"] == []


class TestMainPathDrift:
    """``check_i18n_param_signatures.main`` 在源 ``en.json`` 缺失时须 exit 2。"""

    def _run_main(
        self,
        argv: list[str],
        web_locales: Path,
        vscode_locales: Path,
        capsys: pytest.CaptureFixture[str],
        web_js: Path | None = None,
        vscode_pkg: Path | None = None,
    ) -> tuple[int, str, str]:
        """Helper：run main() with locale & JS source directories
        monkey-patched on a fresh module load (避免污染 module-level
        ``CHK`` 给同 process 其他测试)。capture stdout/stderr, return
        (rc, out, err)."""
        import importlib.util as _ilu

        spec = _ilu.spec_from_file_location("_chk_param_isolated", SCRIPT)
        assert spec is not None and spec.loader is not None
        mod = _ilu.module_from_spec(spec)
        sys.modules["_chk_param_isolated"] = mod
        spec.loader.exec_module(mod)
        # ty 看不到动态加载模块的 module-level 常量，用 ignore 注释抑制
        # unresolved-attribute false-positive；运行时直接属性赋值等价。
        mod.WEB_LOCALES_DIR = web_locales  # ty: ignore[missing-attribute]
        mod.VSCODE_LOCALES_DIR = vscode_locales  # ty: ignore[missing-attribute]
        # 合成的 locale 没有真实 key；不关掉 Rust 源码的话，页面 crate 里的每个 key 都会报 unknown-key。
        mod.RUST_SRC_GLOBS = ()  # ty: ignore[missing-attribute]
        if web_js is not None:
            mod.WEB_JS_DIR = web_js  # ty: ignore[missing-attribute]
        if vscode_pkg is not None:
            mod.VSCODE_PKG_DIR = vscode_pkg  # ty: ignore[missing-attribute]
        rc = mod.main(argv)
        captured = capsys.readouterr()
        return rc, captured.out, captured.err

    def test_missing_web_en_returns_2_with_tag(
        self, tmp_path: Path, capsys: pytest.CaptureFixture[str]
    ) -> None:
        """Web ``en.json`` 缺失时 ``main`` 应返回 2 并在 stderr 说明路径。"""
        web_locales = tmp_path / "web_locales_no_en"
        vscode_locales = tmp_path / "vscode_locales"
        web_locales.mkdir()
        vscode_locales.mkdir()
        (vscode_locales / "en.json").write_text("{}", encoding="utf-8")

        rc, _out, err = self._run_main(
            ["--strict"], web_locales, vscode_locales, capsys
        )
        assert rc == 2, (
            f"missing web en.json must yield exit 2 (got {rc}); stderr:\n{err}"
        )
        assert "source locale file not found" in err, (
            f"diagnostic must say that the file is missing; stderr:\n{err}"
        )
        assert "Web UI 源 locale" in err, f"label missing; stderr:\n{err}"

    def test_missing_vscode_en_returns_2_with_tag(
        self, tmp_path: Path, capsys: pytest.CaptureFixture[str]
    ) -> None:
        """VS Code ``en.json`` 缺失 → 同款 fail 2."""
        web_locales = tmp_path / "web_locales"
        vscode_locales = tmp_path / "vscode_locales_no_en"
        web_locales.mkdir()
        vscode_locales.mkdir()
        (web_locales / "en.json").write_text("{}", encoding="utf-8")

        rc, _out, err = self._run_main(
            ["--strict"], web_locales, vscode_locales, capsys
        )
        assert rc == 2, (
            f"missing vscode en.json must yield exit 2 (got {rc}); stderr:\n{err}"
        )
        assert "source locale file not found" in err
        assert "VS Code 源 locale" in err

    def test_both_missing_lists_both_paths(
        self, tmp_path: Path, capsys: pytest.CaptureFixture[str]
    ) -> None:
        """两个 ``en.json`` 都缺时 stderr 必须列出两条 missing 信息。"""
        web_locales = tmp_path / "web_locales_no_en"
        vscode_locales = tmp_path / "vscode_locales_no_en"
        web_locales.mkdir()
        vscode_locales.mkdir()

        rc, _out, err = self._run_main(
            ["--strict"], web_locales, vscode_locales, capsys
        )
        assert rc == 2
        assert "Web UI 源 locale" in err
        assert "VS Code 源 locale" in err
        assert err.count("Absolute path") == 2

    def test_happy_path_returns_0(
        self, tmp_path: Path, capsys: pytest.CaptureFixture[str]
    ) -> None:
        """两个 ``en.json`` 都存在且无 mismatch → exit 0。

        端到端验证：layer-0 不误伤 happy path。注意必须也 patch
        ``WEB_JS_DIR`` / ``VSCODE_PKG_DIR`` 到空目录，否则 ``_scan_*``
        会扫真实仓库代码、找到 t() call site 的 keys，但 monkey-patched
        locale 是 ``{}`` 空 → 所有 keys 报 unknown-key。"""
        web_locales = tmp_path / "web_locales"
        vscode_locales = tmp_path / "vscode_locales"
        web_js = tmp_path / "web_js"
        vscode_pkg = tmp_path / "vscode_pkg"
        web_locales.mkdir()
        vscode_locales.mkdir()
        web_js.mkdir()
        vscode_pkg.mkdir()
        (web_locales / "en.json").write_text("{}", encoding="utf-8")
        (vscode_locales / "en.json").write_text("{}", encoding="utf-8")

        rc, out, _err = self._run_main(
            ["--strict"],
            web_locales,
            vscode_locales,
            capsys,
            web_js=web_js,
            vscode_pkg=vscode_pkg,
        )
        assert rc == 0, f"happy path must exit 0 (got {rc}); stdout:\n{out}"

    def test_a_scan_that_fails_exits_1_even_without_strict(
        self, tmp_path: Path, capsys: pytest.CaptureFixture[str]
    ) -> None:
        """扫描本身出错（``en.json`` 不是合法 JSON）时，不带 ``--strict`` 也退出 1。"""
        web_locales = tmp_path / "web_locales"
        vscode_locales = tmp_path / "vscode_locales"
        web_js = tmp_path / "web_js"
        vscode_pkg = tmp_path / "vscode_pkg"
        for folder in (web_locales, vscode_locales, web_js, vscode_pkg):
            folder.mkdir()
        (web_locales / "en.json").write_text("not json", encoding="utf-8")
        (vscode_locales / "en.json").write_text("{}", encoding="utf-8")

        rc, _out, err = self._run_main(
            [],
            web_locales,
            vscode_locales,
            capsys,
            web_js=web_js,
            vscode_pkg=vscode_pkg,
        )
        assert rc == 1
        assert "scan failed" in err

    def test_diagnostic_includes_remediation_hint(
        self, tmp_path: Path, capsys: pytest.CaptureFixture[str]
    ) -> None:
        """缺 locale 源文件时 stderr 须提示如何修正路径常量。"""
        web_locales = tmp_path / "web_locales_no_en"
        vscode_locales = tmp_path / "vscode_locales_no_en"
        web_locales.mkdir()
        vscode_locales.mkdir()

        rc, _out, err = self._run_main(
            ["--strict"], web_locales, vscode_locales, capsys
        )
        assert rc == 2
        assert "WEB_LOCALES_DIR" in err
        assert "VSCODE_LOCALES_DIR" in err


def _sites(src: str) -> list[tuple[str, set[str] | None]]:
    """``(key, provided)`` of each Rust i18n call in ``src``."""
    return [(key, provided) for _line, key, provided in CHK._rust_call_sites(src)]


class TestRustCallSites:
    """What the Rust analysis reads as a call, and which parameters it says the call passes."""

    def test_an_inline_slice_of_tuples(self) -> None:
        src = (
            "fn f(words: &Words) -> String {\n"
            '    words.t("status.sizeLabelKB", &[("name", name), ("size", &size)])\n'
            "}\n"
        )
        assert _sites(src) == [("status.sizeLabelKB", {"name", "size"})]

    def test_the_parameters_of_status_are_its_third_argument(self) -> None:
        src = (
            "fn f() -> Status {\n"
            '    status("status.processProgress", Level::Info,\n'
            '        &[("done", count(d)), ("total", count(t))])\n'
            "}\n"
        )
        assert _sites(src) == [("status.processProgress", {"done", "total"})]

    def test_issue_with_and_issue_bare(self) -> None:
        src = (
            "fn f() {\n"
            '    Issue::with("validation.fileTooSmall", &[("size", JsValue::Number(1.0))]);\n'
            '    Issue::bare("validation.noFile");\n'
            "}\n"
        )
        assert _sites(src) == [
            ("validation.fileTooSmall", {"size"}),
            ("validation.noFile", set()),
        ]

    def test_none_and_empty_values_pass_nothing(self) -> None:
        src = (
            "fn f(t: &T) {\n"
            '    t.t("page.a", None);\n'
            '    t.t("page.b", Some(&Params::new()));\n'
            '    t.t("page.c", &[]);\n'
            "}\n"
        )
        assert _sites(src) == [
            ("page.a", set()),
            ("page.b", set()),
            ("page.c", set()),
        ]

    def test_a_variable_that_is_filled_by_insert(self) -> None:
        src = (
            "fn f(translate: &T) -> String {\n"
            "    let mut args = Args::new();\n"
            '    args.insert("name".to_owned(), alt.into());\n'
            '    args.insert(String::from("size"), 1.into());\n'
            '    args.insert("x".into(), 2.into());\n'
            '    args.insert("y".to_string(), 3.into());\n'
            '    translate.t("page.imageEnlargeNamed", Some(&args))\n'
            "}\n"
        )
        assert _sites(src) == [("page.imageEnlargeNamed", {"name", "size", "x", "y"})]

    def test_an_insert_in_a_branch_counts(self) -> None:
        src = (
            "fn f(t: &T) {\n"
            "    let mut args = Args::new();\n"
            '    if cond { args.insert("a".to_owned(), 1.into()); }\n'
            '    t.t("page.x", Some(&args))\n'
            "}\n"
        )
        assert _sites(src) == [("page.x", {"a"})]

    def test_an_insert_after_the_call_does_not_count(self) -> None:
        src = (
            "fn f(t: &T) {\n"
            "    let mut args = Args::new();\n"
            '    let s = t.t("page.x", Some(&args));\n'
            '    args.insert("late".to_owned(), 1.into());\n'
            "}\n"
        )
        assert _sites(src) == [("page.x", set())]

    def test_a_variable_that_starts_with_an_array_of_tuples(self) -> None:
        src = (
            "fn f(translate: &mut dyn FnMut(&str, Option<&Params>) -> String) {\n"
            '    let args = serde_json::Map::from_iter([("count".to_owned(), json_number(n))]);\n'
            '    translate("status.maxImages", Some(&args));\n'
            '    let params = params_of(&[("count", count(MAX)), ("max", count(M))]);\n'
            '    translate("status.maxImages", Some(&params));\n'
            "}\n"
        )
        assert _sites(src) == [
            ("status.maxImages", {"count"}),
            ("status.maxImages", {"count", "max"}),
        ]

    def test_params_from_inside_a_helper_call(self) -> None:
        src = (
            "fn f(page: &Page) -> String {\n"
            '    page.words().translate("status.imageError", Some(&args_of(&Params::from([\n'
            '        ("reason".to_owned(), JsValue::String(reason.to_owned())),\n'
            "    ]))))\n"
            "}\n"
        )
        assert _sites(src) == [("status.imageError", {"reason"})]

    def test_the_last_binding_of_a_name_wins(self) -> None:
        src = (
            "fn f(t: &T) {\n"
            "    let mut args = Args::new();\n"
            '    args.insert("old".to_owned(), 1.into());\n'
            "    let mut args = Args::new();\n"
            '    args.insert("new".to_owned(), 1.into());\n'
            '    t.t("page.x", Some(&args))\n'
            "}\n"
        )
        assert _sites(src) == [("page.x", {"new"})]

    def test_a_closure_sees_the_variable_of_its_function(self) -> None:
        src = (
            "fn f(t: &T) {\n"
            "    let mut args = Args::new();\n"
            '    args.insert("a".to_owned(), 1.into());\n'
            '    let g = || t.t("page.x", Some(&args));\n'
            "}\n"
        )
        assert _sites(src) == [("page.x", {"a"})]

    @pytest.mark.parametrize(
        "body",
        [
            'let mut args = Args::new(); fill(&mut args); t.t("page.x", Some(&args))',
            'let mut args = Args::new(); args.extend(other); t.t("page.x", Some(&args))',
            'let mut args = Args::new(); args.remove("a"); t.t("page.x", Some(&args))',
            'let mut args = Args::new(); args.insert(name.to_owned(), v); t.t("page.x", Some(&args))',
            'let args = build(); t.t("page.x", Some(&args))',
            'let args; args = Args::new(); t.t("page.x", Some(&args))',
            't.t("page.x", Some(&self.args))',
            't.t("page.x", Some(args))',
            't.t("page.x", &[(name, v)])',
            't.t("page.x", &[("a", v), other])',
            't.t("page.x", &[("a", v); 3])',
        ],
    )
    def test_what_cannot_be_known_is_none(self, body: str) -> None:
        assert _sites("fn f(t: &T) { " + body + "; }\n") == [("page.x", None)]

    def test_a_variable_of_another_function_is_not_seen(self) -> None:
        src = (
            "fn a() { let mut args = Args::new(); "
            'args.insert("x".to_owned(), 1.into()); }\n'
            'fn b(args: Args, t: &T) { t.t("page.y", Some(&args)) }\n'
        )
        assert _sites(src) == [("page.y", None)]

    def test_a_missing_parameter_slot_says_nothing(self) -> None:
        src = (
            "fn f() {\n"
            '    say("env.secureOrigin");\n'
            '    status("page.x", Level::Info);\n'
            '    t.t("page.y");\n'
            "}\n"
        )
        assert _sites(src) == [
            ("env.secureOrigin", None),
            ("page.x", None),
            ("page.y", None),
        ]

    def test_tl_takes_no_parameters(self) -> None:
        src = 'fn f() { tl("page.a", FALLBACK); tl("page.b", FALLBACK, more); }\n'
        assert _sites(src) == [("page.a", set()), ("page.b", None)]

    def test_a_struct_with_key_and_params_fields(self) -> None:
        src = (
            "fn f() -> ListView {\n"
            "    let mut params = Params::new();\n"
            '    params.insert("count".to_owned(), JsValue::from(rows));\n'
            "    ListView {\n"
            '        count: Say::Key { key: "settings.promptListCount", params },\n'
            "        empty: false,\n"
            "    }\n"
            "}\n"
        )
        assert _sites(src) == [("settings.promptListCount", {"count"})]

    def test_a_params_field_with_an_expression(self) -> None:
        src = (
            "fn f() -> Status {\n"
            "    Status { level: Level::Success,\n"
            '        key: "status.clipboardAdded",\n'
            '        params: Params::from([("count".to_owned(), JsValue::Number(1.0))]) }\n'
            "}\n"
        )
        assert _sites(src) == [("status.clipboardAdded", {"count"})]

    def test_a_struct_without_a_params_field_is_not_a_call(self) -> None:
        src = 'fn f() -> Row { Row { key: "page.title", label: label() } }\n'
        assert _sites(src) == []

    def test_what_is_not_a_call(self) -> None:
        src = (
            "fn f() {\n"
            '    let a = format("page.a");\n'
            '    status!("page.b");\n'
            '    let c = lookup(table, "page.c");\n'
            '    say("page.d".to_owned());\n'
            '    let e = [("page.e", 1)];\n'
            "    let g = KEY_CONST;\n"
            '    // say("page.h")\n'
            "}\n"
            'const KEY: &str = "page.i";\n'
        )
        assert _sites(src) == []

    def test_test_code_is_not_scanned(self) -> None:
        src = (
            "#[cfg(test)]\nmod tests {\n"
            '    fn t(w: &W) { w.t("status.sizeLabelKB", &[("wrong", 1)]); }\n'
            "}\n"
            '#[test]\nfn one() { say("page.x"); }\n'
        )
        assert _sites(src) == []

    def test_the_line_is_the_line_of_the_key(self) -> None:
        src = 'fn f(t: &T) {\n    t.t(\n        "page.x",\n        None,\n    );\n}\n'
        assert [line for line, _key, _p in CHK._rust_call_sites(src)] == [3]

    def test_a_key_with_a_brace_in_the_text_before_it_still_parses(self) -> None:
        src = 'fn f(t: &T) { let s = "}"; let c = \'{\'; t.t("page.x", None); }\n'
        assert _sites(src) == [("page.x", set())]


class TestRustJudgement:
    """Placeholders against the parameters of a call, on small trees in a temporary directory."""

    PLACEHOLDERS = {"page.hello": {"user"}, "page.plain": set()}
    KNOWN = set(PLACEHOLDERS)
    LIB = "crates/aiia-ui/src/lib.rs"

    def _issues(self, root: Path, files: dict[str, str]) -> list[dict]:
        for name, text in files.items():
            path = root / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(text, encoding="utf-8")
        return CHK._collect_rust(self.PLACEHOLDERS, self.KNOWN, root)

    def test_a_call_that_passes_what_the_text_needs_is_fine(
        self, tmp_path: Path
    ) -> None:
        src = 'fn f(t: &T) { t.t("page.hello", &[("user", u)]); t.t("page.plain", None); }\n'
        assert self._issues(tmp_path, {self.LIB: src}) == []

    def test_a_missing_parameter(self, tmp_path: Path) -> None:
        issues = self._issues(
            tmp_path, {self.LIB: 'fn f(t: &T) { t.t("page.hello", None); }\n'}
        )
        assert issues == [
            {
                "file": self.LIB,
                "line": 1,
                "key": "page.hello",
                "kind": "missing-params",
                "missing": ["user"],
                "extra": [],
            }
        ]

    def test_an_extra_parameter(self, tmp_path: Path) -> None:
        src = 'fn f(t: &T) { t.t("page.plain", &[("x", 1)]); }\n'
        issues = self._issues(tmp_path, {self.LIB: src})
        assert [(i["kind"], i["missing"], i["extra"]) for i in issues] == [
            ("extra-params", [], ["x"])
        ]

    def test_a_misspelled_parameter_is_both(self, tmp_path: Path) -> None:
        src = 'fn f(t: &T) { t.t("page.hello", &[("usr", 1)]); }\n'
        issues = self._issues(tmp_path, {self.LIB: src})
        assert [(i["kind"], i["missing"], i["extra"]) for i in issues] == [
            ("both", ["user"], ["usr"])
        ]

    def test_a_key_that_the_locale_lacks(self, tmp_path: Path) -> None:
        src = 'fn f(t: &T) { t.t("page.nothing", None); }\n'
        issues = self._issues(tmp_path, {self.LIB: src})
        assert [(i["key"], i["kind"]) for i in issues] == [
            ("page.nothing", "unknown-key")
        ]

    def test_a_plain_message_is_not_an_unknown_key(self, tmp_path: Path) -> None:
        src = 'fn f() { status("Copied to the clipboard", StatusKind::Info); }\n'
        assert self._issues(tmp_path, {self.LIB: src}) == []

    def test_a_call_whose_parameters_are_unknown_is_not_reported(
        self, tmp_path: Path
    ) -> None:
        src = 'fn f(t: &T, args: &Args) { t.t("page.hello", Some(args)); }\n'
        assert self._issues(tmp_path, {self.LIB: src}) == []

    def test_test_files_are_not_scanned(self, tmp_path: Path) -> None:
        files = {
            self.LIB: "#[cfg(test)]\nmod tests;\n",
            "crates/aiia-ui/src/tests.rs": 'fn f(t: &T) { t.t("page.hello", None); }\n',
        }
        assert self._issues(tmp_path, files) == []

    def test_both_page_crates_and_the_server_crate_are_scanned(
        self, tmp_path: Path
    ) -> None:
        call = 'fn f(t: &T) { t.t("page.hello", None); }\n'
        files = {
            "crates/aiia-ui/src/a.rs": call,
            "crates/aiia-ui-core/src/b.rs": call,
            "crates/ai-intervention-agent/src/c.rs": call,
            "crates/other/src/d.rs": call,
        }
        issues = self._issues(tmp_path, files)
        assert sorted(i["file"] for i in issues) == [
            "crates/ai-intervention-agent/src/c.rs",
            "crates/aiia-ui-core/src/b.rs",
            "crates/aiia-ui/src/a.rs",
        ]

    def test_a_known_extra_parameter_is_not_reported(
        self, tmp_path: Path, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        monkeypatch.setattr(CHK, "KNOWN_EXTRA_PARAMS", {("page.plain", "x"): "known"})
        src = 'fn f(t: &T) { t.t("page.plain", &[("x", 1)]); t.t("page.plain", &[("y", 1)]); }\n'
        issues = self._issues(tmp_path, {self.LIB: src})
        assert [i["extra"] for i in issues] == [["y"]]

    def test_scan_reports_the_rust_issues_of_the_web_surface(
        self, tmp_path: Path, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        web_locales = tmp_path / "src" / "ai_intervention_agent" / "static" / "locales"
        vscode_locales = tmp_path / "packages" / "vscode" / "locales"
        web_locales.mkdir(parents=True)
        vscode_locales.mkdir(parents=True)
        (web_locales / "en.json").write_text(
            '{ "page": { "hello": "Hi {{user}}!" } }', encoding="utf-8"
        )
        (vscode_locales / "en.json").write_text("{}", encoding="utf-8")
        lib = tmp_path / self.LIB
        lib.parent.mkdir(parents=True)
        lib.write_text('fn f(t: &T) { t.t("page.hello", None); }\n', encoding="utf-8")
        monkeypatch.setattr(CHK, "ROOT", tmp_path)
        monkeypatch.setattr(CHK, "WEB_LOCALES_DIR", web_locales)
        monkeypatch.setattr(CHK, "WEB_JS_DIR", tmp_path / "no-js")
        monkeypatch.setattr(CHK, "VSCODE_LOCALES_DIR", vscode_locales)
        monkeypatch.setattr(CHK, "VSCODE_PKG_DIR", tmp_path / "packages" / "vscode")
        report = CHK.scan()
        assert [(i["file"], i["kind"], i["missing"]) for i in report["web"]] == [
            (self.LIB, "missing-params", ["user"])
        ]
        assert report["vscode"] == []


class TestKnownExtraParams:
    """The table of extra parameters that exist today holds what is needed and no more."""

    def _en(self) -> dict[str, set[str]]:
        flat = CHK._flatten(CHK._load_json(CHK.WEB_LOCALES_DIR / "en.json"))
        return {key: CHK._placeholders_in(text) for key, text in flat.items()}

    def test_the_table_holds_the_id_of_the_new_task_text(self) -> None:
        assert set(CHK.KNOWN_EXTRA_PARAMS) == {("notify.newTask", "id")}

    def test_every_entry_is_still_needed(self) -> None:
        placeholders = self._en()
        for key, param in CHK.KNOWN_EXTRA_PARAMS:
            assert key in placeholders, f"{key} left the locale: drop the entry"
            assert param not in placeholders[key], (
                f"{key} has {{{{{param}}}}} now: drop the entry"
            )

    def test_without_the_table_exactly_those_entries_are_reported(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        monkeypatch.setattr(CHK, "KNOWN_EXTRA_PARAMS", {})
        placeholders = self._en()
        issues = CHK._collect_rust(placeholders, set(placeholders))
        assert {(i["key"], tuple(i["extra"])) for i in issues} == {
            ("notify.newTask", ("id",))
        }


class TestRustOnTheRepository:
    def test_the_analysis_judges_the_calls_that_carry_parameters(self) -> None:
        """If the page code changes the shape of its calls, the analysis goes quiet. Count the
        calls that it judges for keys with placeholders, so that a quiet scan is noticed."""
        placeholders = {
            key: CHK._placeholders_in(text)
            for key, text in CHK._flatten(
                CHK._load_json(CHK.WEB_LOCALES_DIR / "en.json")
            ).items()
        }
        judged = 0
        for path in CHK.rust_sources(CHK.ROOT, CHK.RUST_SRC_GLOBS):
            src = path.read_text(encoding="utf-8")
            for _line, key, provided in CHK._rust_call_sites(src):
                if placeholders.get(key) and provided is not None:
                    judged += 1
        assert judged >= 20, (
            f"only {judged} calls with parameters were judged: "
            "check _RS_CALLEES and the call shapes of the page code"
        )

    def test_the_rust_sources_have_no_mismatch(self) -> None:
        flat = CHK._flatten(CHK._load_json(CHK.WEB_LOCALES_DIR / "en.json"))
        placeholders = {key: CHK._placeholders_in(text) for key, text in flat.items()}
        assert CHK._collect_rust(placeholders, set(flat)) == []


if __name__ == "__main__":
    pytest.main([__file__, "-v"])
