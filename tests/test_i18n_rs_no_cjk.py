"""``scripts/check_i18n_rs_no_cjk.py`` keeps CJK text out of the Rust page sources.

The page crates (``crates/aiia-ui*``) show text from locale JSON, looked up by key. The
script is the Rust twin of ``check_i18n_js_no_cjk.py``. These tests pin what it allows and what
it rejects on small trees written to a temporary directory, the exit codes, and the one table
of known literals. The last class runs it on the repository.
"""

from __future__ import annotations

import importlib.util
import io
import sys
from contextlib import redirect_stderr, redirect_stdout
from pathlib import Path

import pytest

REPO_ROOT = Path(__file__).resolve().parent.parent
SCRIPT = REPO_ROOT / "scripts" / "check_i18n_rs_no_cjk.py"


def _load():
    spec = importlib.util.spec_from_file_location("_aiia_check_i18n_rs_no_cjk", SCRIPT)
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    return module


CHK = _load()

LIB = "crates/aiia-ui/src/lib.rs"


def _tree(root: Path, files: dict[str, str]) -> Path:
    for name, text in files.items():
        path = root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8")
    return root


def _found(root: Path) -> list[tuple[str, int, str]]:
    return [
        (path.relative_to(root).as_posix(), line, literal)
        for path, line, literal in CHK.collect_violations(root)
    ]


def _run(*argv: str) -> tuple[int, str, str]:
    out, err = io.StringIO(), io.StringIO()
    with redirect_stdout(out), redirect_stderr(err):
        code = CHK.main(list(argv))
    return code, out.getvalue(), err.getvalue()


class TestWhatIsRejected:
    def test_a_plain_string(self, tmp_path: Path) -> None:
        _tree(tmp_path, {LIB: 'fn a() {\n    let s = "新任务";\n}\n'})
        assert _found(tmp_path) == [(LIB, 2, "新任务")]

    def test_an_escape_is_decoded_first(self, tmp_path: Path) -> None:
        _tree(tmp_path, {LIB: 'fn a() { let s = "\\u{65b0}\\u{4efb}"; }\n'})
        assert _found(tmp_path) == [(LIB, 1, "新任")]

    def test_a_raw_string(self, tmp_path: Path) -> None:
        _tree(tmp_path, {LIB: 'fn a() { let s = r#"he said "你好""#; }\n'})
        assert [line for _f, line, _l in _found(tmp_path)] == [1]

    def test_a_char(self, tmp_path: Path) -> None:
        _tree(tmp_path, {LIB: "fn a() { let c = '中'; }\n"})
        assert _found(tmp_path) == [(LIB, 1, "中")]

    def test_a_c_string(self, tmp_path: Path) -> None:
        _tree(tmp_path, {LIB: 'fn a() { let c = c"中文"; }\n'})
        assert [literal for _f, _l, literal in _found(tmp_path)] == ["中文"]

    @pytest.mark.parametrize("text", ["こんにちは", "カタカナ", "한국어"])
    def test_hiragana_katakana_and_hangul(self, tmp_path: Path, text: str) -> None:
        _tree(tmp_path, {LIB: f'fn a() {{ let s = "{text}"; }}\n'})
        assert [literal for _f, _l, literal in _found(tmp_path)] == [text]

    def test_slashes_inside_a_string_do_not_hide_it(self, tmp_path: Path) -> None:
        _tree(tmp_path, {LIB: 'fn a() { let s = "// 中文"; }\n'})
        assert len(_found(tmp_path)) == 1

    def test_a_string_after_a_lifetime(self, tmp_path: Path) -> None:
        _tree(tmp_path, {LIB: "fn a<'a>(x: &'a str) { let s = \"中\"; }\n"})
        assert len(_found(tmp_path)) == 1

    def test_production_code_after_a_test_module(self, tmp_path: Path) -> None:
        src = (
            "#[cfg(test)]\nmod tests {\n"
            '    fn t() { let s = "}"; let c = \'{\'; let z = "中"; }\n'
            "}\n"
            'fn real() { let s = "新"; }\n'
        )
        _tree(tmp_path, {LIB: src})
        assert _found(tmp_path) == [(LIB, 5, "新")]

    def test_every_page_crate_is_scanned(self, tmp_path: Path) -> None:
        _tree(
            tmp_path,
            {
                "crates/aiia-ui/src/a.rs": 'fn a() { let s = "一"; }\n',
                "crates/aiia-ui-core/src/b.rs": 'fn b() { let s = "二"; }\n',
                "crates/aiia-ui-lottie/src/c.rs": 'fn c() { let s = "三"; }\n',
            },
        )
        assert [f for f, _l, _x in _found(tmp_path)] == [
            "crates/aiia-ui/src/a.rs",
            "crates/aiia-ui-core/src/b.rs",
            "crates/aiia-ui-lottie/src/c.rs",
        ]

    def test_the_server_crate_is_not_a_page_crate(self, tmp_path: Path) -> None:
        _tree(
            tmp_path,
            {
                LIB: "fn a() {}\n",
                "crates/ai-intervention-agent/src/lib.rs": 'fn a() { let s = "中"; }\n',
            },
        )
        assert _found(tmp_path) == []


class TestWhatIsAllowed:
    def test_comments(self, tmp_path: Path) -> None:
        src = (
            "// 行注释\n/// 文档注释\n//! 内部文档\n/* 块注释 /* 嵌套 */ 还是注释 */\n"
            "fn a() {}\n"
        )
        _tree(tmp_path, {LIB: src})
        assert _found(tmp_path) == []

    def test_a_test_module_in_the_file(self, tmp_path: Path) -> None:
        src = '#[cfg(test)]\nmod tests {\n    const A: &str = "中文";\n}\n'
        _tree(tmp_path, {LIB: src})
        assert _found(tmp_path) == []

    def test_a_test_function(self, tmp_path: Path) -> None:
        _tree(tmp_path, {LIB: '#[test]\nfn t() { assert_eq!(f(), "中文"); }\n'})
        assert _found(tmp_path) == []

    def test_a_file_that_is_all_test_code(self, tmp_path: Path) -> None:
        _tree(tmp_path, {LIB: '#![cfg(test)]\nconst A: &str = "中文";\n'})
        assert _found(tmp_path) == []

    def test_a_test_module_in_its_own_file(self, tmp_path: Path) -> None:
        _tree(
            tmp_path,
            {
                LIB: "#[cfg(test)]\nmod tests;\n",
                "crates/aiia-ui/src/tests.rs": 'const A: &str = "中文";\n',
            },
        )
        assert _found(tmp_path) == []

    def test_a_module_directory_that_belongs_to_a_test_module(
        self, tmp_path: Path
    ) -> None:
        _tree(
            tmp_path,
            {
                "crates/aiia-ui/src/settings.rs": "#[cfg(test)]\nmod tests;\n",
                "crates/aiia-ui/src/settings/tests.rs": "mod gap;\n",
                "crates/aiia-ui/src/settings/tests/gap.rs": 'const A: &str = "中";\n',
            },
        )
        assert _found(tmp_path) == []

    def test_a_tests_directory(self, tmp_path: Path) -> None:
        _tree(tmp_path, {"crates/aiia-ui/src/tests/case.rs": 'const A: &str = "中";\n'})
        assert _found(tmp_path) == []

    def test_a_char_range_that_detects_chinese(self, tmp_path: Path) -> None:
        src = "fn a(c: char) -> bool { ('\\u{3400}'..='\\u{9fff}').contains(&c) }\n"
        _tree(tmp_path, {LIB: src})
        assert _found(tmp_path) == []

    def test_the_marker_on_the_line_of_the_literal(self, tmp_path: Path) -> None:
        src = 'fn a() { let s = "和"; } // aiia:i18n-allow-cjk\n'
        _tree(tmp_path, {LIB: src})
        assert _found(tmp_path) == []

    def test_the_marker_does_not_cover_the_next_line(self, tmp_path: Path) -> None:
        src = '// aiia:i18n-allow-cjk\nfn a() { let s = "和"; }\n'
        _tree(tmp_path, {LIB: src})
        assert len(_found(tmp_path)) == 1

    def test_no_cjk_at_all(self, tmp_path: Path) -> None:
        _tree(tmp_path, {LIB: "fn a() { let s = \"plain\"; let c = 'x'; }\n"})
        assert _found(tmp_path) == []

    def test_chinese_punctuation_is_not_cjk_text(self, tmp_path: Path) -> None:
        _tree(tmp_path, {LIB: 'fn a() { let s = "。、！？"; }\n'})
        assert _found(tmp_path) == []


class TestKnownLiterals:
    FORMAT = "crates/aiia-ui-core/src/i18n/format.rs"

    def test_the_table_holds_only_the_list_conjunction(self) -> None:
        assert set(CHK.KNOWN_LITERALS) == {self.FORMAT}
        assert set(CHK.KNOWN_LITERALS[self.FORMAT]) == {"和"}

    def test_a_known_literal_passes_in_its_file(self, tmp_path: Path) -> None:
        _tree(tmp_path, {self.FORMAT: 'fn a() { let s = "\\u{548c}"; }\n'})
        assert _found(tmp_path) == []

    def test_the_same_literal_fails_in_another_file(self, tmp_path: Path) -> None:
        _tree(tmp_path, {LIB: 'fn a() { let s = "\\u{548c}"; }\n'})
        assert len(_found(tmp_path)) == 1

    def test_another_literal_fails_in_the_known_file(self, tmp_path: Path) -> None:
        _tree(
            tmp_path, {self.FORMAT: 'fn a() { let s = "\\u{548c}"; let t = "中"; }\n'}
        )
        assert [literal for _f, _l, literal in _found(tmp_path)] == ["中"]

    def test_every_entry_is_still_needed(self) -> None:
        """An entry whose literal is gone, or is marked now, is dropped from the table."""
        for name, literals in CHK.KNOWN_LITERALS.items():
            path = REPO_ROOT / name
            assert path.is_file(), f"{name} is gone: drop it from KNOWN_LITERALS"
            unmarked = {text for _line, text in CHK.scan_file(path)}
            for literal in literals:
                assert literal in unmarked, (
                    f"{name}: {literal!r} is gone or carries "
                    f"'{CHK.ALLOW_MARKER}' now: drop it from KNOWN_LITERALS"
                )


class TestExitCodes:
    def test_zero_and_the_ok_line(self, tmp_path: Path) -> None:
        _tree(tmp_path, {LIB: 'fn a() { let s = "plain"; }\n'})
        code, out, err = _run("--root", str(tmp_path))
        assert code == 0
        assert out.startswith("OK:")
        assert err == ""

    def test_one_and_the_place_of_each_violation(self, tmp_path: Path) -> None:
        _tree(tmp_path, {LIB: 'fn a() {}\nfn b() { let s = "新任务"; }\n'})
        code, out, err = _run("--root", str(tmp_path))
        assert code == 1
        assert out.splitlines() == [f"{LIB}:2: hardcoded CJK string literal: '新任务'"]
        assert "Found 1 hardcoded CJK string literal" in err
        assert "aiia:i18n-allow-cjk" in err

    def test_two_when_there_is_no_page_crate(self, tmp_path: Path) -> None:
        code, _out, err = _run("--root", str(tmp_path))
        assert code == 2
        assert "ERROR" in err
        assert "A missing directory is an error, not a pass" in err

    def test_two_when_the_crates_have_no_src_directory(self, tmp_path: Path) -> None:
        _tree(tmp_path, {"crates/aiia-ui/Cargo.toml": ""})
        assert _run("--root", str(tmp_path))[0] == 2

    def test_a_long_literal_is_cut_in_the_report(self, tmp_path: Path) -> None:
        _tree(tmp_path, {LIB: f'fn a() {{ let s = "{"中" * 100}"; }}\n'})
        _code, out, _err = _run("--root", str(tmp_path))
        assert out.rstrip().endswith("...'")


class TestTheRepository:
    def test_the_page_crates_have_no_hardcoded_cjk(self) -> None:
        found = [
            f"{path.relative_to(REPO_ROOT).as_posix()}:{line}: {literal!r}"
            for path, line, literal in CHK.collect_violations(REPO_ROOT)
        ]
        assert found == [], "\n".join(found)

    def test_the_scan_finds_the_page_sources(self) -> None:
        roots = [p.relative_to(REPO_ROOT).as_posix() for p in CHK.scan_roots(REPO_ROOT)]
        assert "crates/aiia-ui/src" in roots
        assert "crates/aiia-ui-core/src" in roots

    def test_the_command_exits_zero(self) -> None:
        code, out, _err = _run()
        assert code == 0
        assert out.startswith("OK:")


if __name__ == "__main__":
    pytest.main([__file__, "-v"])
