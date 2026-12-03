"""The i18n gates read Rust source with a lexer, not with regexes.

``scripts/rs_source_scan.py`` is the base of ``check_i18n_rs_no_cjk.py``,
``check_i18n_orphan_keys.py`` and ``check_i18n_param_signatures.py``. A regex over Rust
source guesses wrong in the same places a regex over JavaScript does. ``//`` inside a string
looks like a comment. A quote inside a raw string, or inside a char literal such as ``'"'``,
looks like the start of a string. A lifetime such as ``'a`` looks like an unclosed char. One
wrong guess shifts the pairing of every quote that follows.

The scanner walks the source once, the way a tokenizer does, and finds test code by the
braces of the item behind ``#[cfg(test)]`` or ``#[test]``. These tests pin its behaviour on
the cases that break a regex, on the rules for test files, and on the source of this
repository, whose token stream must stay balanced.
"""

from __future__ import annotations

import functools
import importlib.util
import sys
from pathlib import Path

import pytest

REPO_ROOT = Path(__file__).resolve().parent.parent
SCANNER_PATH = REPO_ROOT / "scripts" / "rs_source_scan.py"


def _load(name: str, path: Path):
    spec = importlib.util.spec_from_file_location(name, path)
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    return module


scan = _load("_aiia_rs_source_scan", SCANNER_PATH)


def literals(src: str) -> list[tuple[int, str]]:
    return [(lit.line, lit.text) for lit in scan.string_literals(src)]


def texts(src: str) -> list[str]:
    return [text for _line, text in literals(src)]


def production(src: str) -> list[str]:
    """The literals of ``src`` that are not in test code."""
    return [lit.text for lit in scan.string_literals(src) if not lit.in_test]


class TestStringsAndComments:
    def test_slashes_inside_a_string_are_not_a_comment(self) -> None:
        src = 'let base = "http://localhost/"; let label = "新任务";\n'
        assert texts(src) == ["http://localhost/", "新任务"]

    def test_comments_hide_their_text(self) -> None:
        src = (
            '// "line"\n/// "doc"\n//! "inner doc"\n/* "block" */\nlet kept = "kept";\n'
        )
        assert texts(src) == ["kept"]

    def test_block_comments_nest(self) -> None:
        src = '/* a /* "inner" */ "still a comment" */ let d = "d";\n'
        assert texts(src) == ["d"]

    def test_a_comment_marker_after_a_string_still_ends_at_the_line(self) -> None:
        src = 'let a = "a"; // "b"\nlet c = "c";\n'
        assert literals(src) == [(1, "a"), (2, "c")]

    def test_a_raw_string_may_hold_quotes_and_hashes(self) -> None:
        src = 'let a = r"a"; let b = r#"he said "hi""#; let c = r##"x"# y"##;\n'
        assert texts(src) == ["a", 'he said "hi"', 'x"# y']

    def test_a_raw_identifier_is_not_a_raw_string(self) -> None:
        src = 'let r#type = "after";\n'
        assert texts(src) == ["after"]

    def test_escapes_are_decoded(self) -> None:
        src = r'let s = "\u{4e2d}\x41\n\\\"";' + "\n"
        assert texts(src) == ['中A\n\\"']

    def test_a_backslash_at_the_end_of_a_line_joins_the_lines(self) -> None:
        src = 'let s = "a\\\n      b";\n'
        assert texts(src) == ["ab"]

    def test_byte_and_c_string_prefixes(self) -> None:
        src = 'let a = b"abc"; let b = c"def"; let c = br#"g"#; let d = cr"h";\n'
        assert texts(src) == ["abc", "def", "g", "h"]

    def test_a_lifetime_does_not_open_a_char(self) -> None:
        src = "fn f<'a>(x: &'a str) -> &'a str { x }\nlet s = \"after\";\n"
        assert literals(src) == [(2, "after")]

    def test_a_loop_label_does_not_open_a_char(self) -> None:
        src = "'outer: loop { break 'outer; }\nlet s = \"after\";\n"
        assert literals(src) == [(2, "after")]

    def test_char_and_byte_literals(self) -> None:
        src = r"""let a = 'x'; let b = '\''; let c = b'q'; let d = '\u{4e2d}'; let e = '\\'; let f = '"';"""
        chars = [lit.text for lit in scan.string_literals(src) if lit.kind == "char"]
        assert chars == ["x", "'", "q", "中", "\\", '"']

    def test_a_quote_in_a_char_does_not_start_a_string(self) -> None:
        src = 'let q = \'"\'; let s = "after";\n'
        strings = [lit.text for lit in scan.string_literals(src) if lit.kind == "str"]
        assert strings == ["after"]

    def test_an_apostrophe_inside_a_string_is_text(self) -> None:
        assert texts('let s = "it\'s"; let t = "next";\n') == ["it's", "next"]

    def test_line_numbers_follow_newlines_inside_literals(self) -> None:
        src = 'let a = "one\ntwo";\nlet b = "three";\n'
        assert literals(src) == [(1, "one\ntwo"), (3, "three")]

    def test_an_unterminated_string_runs_to_the_end_of_the_file(self) -> None:
        assert texts('let a = "open') == ["open"]

    def test_a_number_before_a_range_is_not_a_float(self) -> None:
        src = 'for i in 0..3 { let s = "in"; }\nlet n = 1.max(2);\n'
        assert texts(src) == ["in"]


class TestCharRanges:
    def test_the_ends_of_a_char_range_are_marked(self) -> None:
        src = "('\\u{3400}'..='\\u{9fff}').contains(&c) && matches!(c, '一'..='鿿')"
        chars = [lit for lit in scan.string_literals(src) if lit.kind == "char"]
        assert [lit.range_end for lit in chars] == [True, True, True, True]

    def test_a_lone_char_is_not_a_range_end(self) -> None:
        chars = [
            lit for lit in scan.string_literals("let c = '中';") if lit.kind == "char"
        ]
        assert [lit.range_end for lit in chars] == [False]

    def test_a_string_is_never_a_range_end(self) -> None:
        assert [lit.range_end for lit in scan.string_literals('let r = "a".."b";')] == [
            False,
            False,
        ]


class TestTestCode:
    def test_a_test_module_is_test_code_and_what_follows_is_not(self) -> None:
        src = (
            'fn real() { let a = "before"; }\n'
            "#[cfg(test)]\n"
            "mod tests {\n"
            '    fn t() { let b = "inside"; }\n'
            "}\n"
            'fn after() { let c = "after"; }\n'
        )
        flags = {lit.text: lit.in_test for lit in scan.string_literals(src)}
        assert flags == {"before": False, "inside": True, "after": False}

    def test_a_test_function_and_a_path_attribute(self) -> None:
        src = (
            '#[test]\nfn one() { let a = "one"; }\n'
            'fn two() { let b = "two"; }\n'
            '#[tokio::test]\nasync fn three() { let c = "three"; }\n'
            '#[wasm_bindgen_test]\nfn four() { let d = "four"; }\n'
        )
        flags = {lit.text: lit.in_test for lit in scan.string_literals(src)}
        assert flags == {"one": True, "two": False, "three": True, "four": True}

    def test_not_test_is_production_code(self) -> None:
        src = '#[cfg(not(test))]\nfn a() { let x = "prod"; }\n'
        assert production(src) == ["prod"]

    def test_all_with_test_is_test_code(self) -> None:
        src = '#[cfg(all(test, feature = "x"))]\nfn a() { let y = "t"; }\n'
        assert "t" not in production(src)

    def test_cfg_attr_test_is_production_code(self) -> None:
        src = '#[cfg_attr(test, derive(Debug))]\nstruct S;\nconst X: &str = "k";\n'
        assert production(src) == ["k"]

    def test_a_feature_named_test_is_not_a_test(self) -> None:
        src = '#[cfg(feature = "test")]\nfn a() { let x = "prod"; }\n'
        assert "prod" in production(src)

    def test_an_inner_attribute_makes_the_whole_file_test_code(self) -> None:
        src = '#![cfg(test)]\nfn a() { let x = "all"; }\nfn b() { let y = "tests"; }\n'
        assert production(src) == []

    def test_braces_in_strings_chars_and_comments_do_not_end_the_item(self) -> None:
        src = (
            "#[cfg(test)]\n"
            "mod tests {\n"
            "    fn f() { let s = \"}\"; let c = '}'; /* } */ // }\n"
            '        let t = "still inside"; }\n'
            "}\n"
            'fn after() { let u = "after"; }\n'
        )
        flags = {lit.text: lit.in_test for lit in scan.string_literals(src)}
        assert flags["still inside"] is True
        assert flags["after"] is False

    def test_a_test_use_ends_at_its_semicolon(self) -> None:
        src = '#[cfg(test)]\nuse foo::bar;\nfn real() { let a = "real"; }\n'
        assert production(src) == ["real"]

    def test_a_test_const_with_an_array_type_ends_at_its_semicolon(self) -> None:
        src = (
            '#[cfg(test)]\nconst A: [&str; 2] = ["a", "b"];\n'
            'fn real() { let c = "real"; }\n'
        )
        assert production(src) == ["real"]

    def test_stacked_attributes_still_reach_the_item(self) -> None:
        src = (
            '#[cfg(test)]\n#[allow(dead_code)]\nmod tests { const A: &str = "in"; }\n'
            'const B: &str = "out";\n'
        )
        assert production(src) == ["out"]

    def test_the_names_of_declared_test_modules(self) -> None:
        src = (
            "#[cfg(test)]\nmod tests;\n"
            "#[cfg(test)]\npub(crate) mod fakes;\n"
            "mod real;\n"
            "#[cfg(test)]\nmod inline { }\n"
        )
        assert scan.declared_test_modules(src) == ["tests", "fakes"]


def _write(root: Path, name: str, text: str = "") -> Path:
    path = root / name
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding="utf-8")
    return path


class TestTestFiles:
    def _names(self, root: Path, files: list[Path]) -> set[str]:
        return {
            path.relative_to(root).as_posix() for path in scan.test_files(files, root)
        }

    def test_a_declared_test_module_and_its_directory(self, tmp_path: Path) -> None:
        files = [
            _write(tmp_path, "src/lib.rs", "#[cfg(test)]\nmod tests;\nmod real;\n"),
            _write(tmp_path, "src/tests.rs"),
            _write(tmp_path, "src/real.rs"),
        ]
        assert self._names(tmp_path, files) == {"src/tests.rs"}

    def test_a_declared_module_with_a_directory_of_files(self, tmp_path: Path) -> None:
        files = [
            _write(tmp_path, "src/settings.rs", "#[cfg(test)]\nmod tests;\n"),
            _write(tmp_path, "src/settings/tests.rs"),
            _write(tmp_path, "src/settings/tests/more.rs"),
            _write(tmp_path, "src/settings/manager.rs"),
        ]
        assert self._names(tmp_path, files) == {
            "src/settings/tests.rs",
            "src/settings/tests/more.rs",
        }

    def test_a_module_declared_in_a_file_that_is_not_a_module_root(
        self, tmp_path: Path
    ) -> None:
        files = [
            _write(tmp_path, "src/tabs/mod.rs", "#[cfg(test)]\nmod with_live;\n"),
            _write(tmp_path, "src/tabs/with_live.rs"),
            _write(tmp_path, "src/tasks_sync.rs", "#[cfg(test)]\nmod fakes;\n"),
            _write(tmp_path, "src/tasks_sync/fakes.rs"),
            _write(tmp_path, "src/tasks_sync/pill.rs"),
        ]
        assert self._names(tmp_path, files) == {
            "src/tabs/with_live.rs",
            "src/tasks_sync/fakes.rs",
        }

    def test_a_module_that_is_a_directory_with_mod_rs(self, tmp_path: Path) -> None:
        files = [
            _write(tmp_path, "src/lib.rs", "#[cfg(test)]\nmod fakes;\n"),
            _write(tmp_path, "src/fakes/mod.rs"),
            _write(tmp_path, "src/fakes/clock.rs"),
        ]
        assert self._names(tmp_path, files) == {
            "src/fakes/mod.rs",
            "src/fakes/clock.rs",
        }

    def test_a_tests_directory_and_a_file_named_tests(self, tmp_path: Path) -> None:
        files = [
            _write(tmp_path, "src/lib.rs"),
            _write(tmp_path, "src/a/tests/case.rs"),
            _write(tmp_path, "src/b/tests.rs"),
            _write(tmp_path, "src/b/testsuite.rs"),
        ]
        assert self._names(tmp_path, files) == {"src/a/tests/case.rs", "src/b/tests.rs"}

    def test_a_directory_named_tests_above_the_root_does_not_count(
        self, tmp_path: Path
    ) -> None:
        root = tmp_path / "tests" / "work"
        files = [_write(root, "src/lib.rs")]
        assert scan.test_files(files, root) == set()


class TestRustSources:
    def test_the_files_of_the_matching_directories_without_test_files(
        self, tmp_path: Path
    ) -> None:
        _write(tmp_path, "crates/aiia-ui/src/lib.rs", "#[cfg(test)]\nmod tests;\n")
        _write(tmp_path, "crates/aiia-ui/src/tests.rs")
        _write(tmp_path, "crates/aiia-ui/src/page/a.rs")
        _write(tmp_path, "crates/aiia-ui-core/src/b.rs")
        _write(tmp_path, "crates/other/src/c.rs")
        _write(tmp_path, "crates/aiia-ui/README.md")
        found = scan.rust_sources(tmp_path, ("crates/aiia-ui*/src",))
        assert [p.relative_to(tmp_path).as_posix() for p in found] == [
            "crates/aiia-ui/src/lib.rs",
            "crates/aiia-ui/src/page/a.rs",
            "crates/aiia-ui-core/src/b.rs",
        ]

    def test_a_pattern_without_a_match_gives_no_files(self, tmp_path: Path) -> None:
        assert scan.rust_sources(tmp_path, ("crates/aiia-ui*/src",)) == []


RUST_ROOTS = ("crates", "xtask", "tools")


@functools.cache
def _tokens_of(path: Path) -> list:
    return scan.tokens(path.read_text(encoding="utf-8"))


class TestTheSourceOfThisRepository:
    """A lexer that loses its place on real code shows up as unbalanced brackets."""

    def _files(self) -> list[Path]:
        files = [
            path
            for name in RUST_ROOTS
            for path in sorted((REPO_ROOT / name).rglob("*.rs"))
            if "target" not in path.relative_to(REPO_ROOT).parts
        ]
        assert len(files) > 100, "the Rust sources moved: update RUST_ROOTS"
        return files

    def test_every_file_lexes_to_balanced_brackets(self) -> None:
        opener = {"(": ")", "[": "]", "{": "}"}
        unbalanced: list[str] = []
        for path in self._files():
            stack: list[str] = []
            ok = True
            for tok in _tokens_of(path):
                if tok.kind != "punct":
                    continue
                if tok.text in opener:
                    stack.append(opener[tok.text])
                elif tok.text in opener.values() and (
                    not stack or stack.pop() != tok.text
                ):
                    ok = False
                    break
            if not ok or stack:
                unbalanced.append(path.relative_to(REPO_ROOT).as_posix())
        assert unbalanced == []

    def test_tokens_are_in_order_and_do_not_overlap(self) -> None:
        bad: list[str] = []
        for path in self._files():
            end = 0
            for tok in _tokens_of(path):
                if tok.start < end or tok.end <= tok.start:
                    bad.append(f"{path.relative_to(REPO_ROOT).as_posix()}:{tok.line}")
                    break
                end = tok.end
        assert bad == []

    def test_a_char_token_is_one_character(self) -> None:
        bad: list[str] = []
        for path in self._files():
            for tok in _tokens_of(path):
                if tok.kind == "char" and len(tok.text) != 1:
                    bad.append(f"{path.relative_to(REPO_ROOT).as_posix()}:{tok.line}")
        assert bad == []


if __name__ == "__main__":
    pytest.main([__file__, "-v"])
