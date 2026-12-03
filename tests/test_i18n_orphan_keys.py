"""``check_i18n_orphan_keys.py`` 扫描器合约（合成 fixture）。

锁定 ``t(...)`` 正则覆盖全部 wrapper、Rust 源码里的字面量怎样算作引用、JSON 输出形状、
``--strict`` / ``--json`` CLI。仓库 dead-key 严格检查在 ``test_runtime_behavior.py``。
"""

from __future__ import annotations

import json
import sys
import tempfile
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
if str(REPO_ROOT) not in sys.path:
    sys.path.insert(0, str(REPO_ROOT))

from scripts.check_i18n_orphan_keys import (
    JS_T_CALL_RE,
    WEB_KEPT_UNREAD,
    WEB_LOCALES_DIR,
    _collect_rust_used,
    _collect_web_used,
    _flatten_keys,
    _strip_source_comments,
    main,
    scan,
)


class TestRegexCoversAllWrappers(unittest.TestCase):
    """The JS_T_CALL_RE regex MUST recognize every wrapper the project
    uses. Production code paths, not hypothetical ones."""

    def test_every_known_wrapper(self) -> None:
        for call, expected in [
            ("t('a.b.c')", "a.b.c"),
            ("_t('foo.bar')", "foo.bar"),
            ("tl('baz.qux')", "baz.qux"),
            ("hostT('statusBar.tasks')", "statusBar.tasks"),
            ("__vuT('validation.x')", "validation.x"),
            ("__domSecT('page.y')", "page.y"),
            ("__ncT('notify.z')", "notify.z"),
            # tOrFallback 三参形式也要认
            ("tOrFallback('notify.q')", "notify.q"),
            ("tOrFallback('notify.r', { id }, `New task: ${id}`)", "notify.r"),
        ]:
            with self.subTest(call=call):
                matches = JS_T_CALL_RE.findall(call)
                self.assertIn(expected, matches, f"regex missed {call!r}")

    def test_property_access_not_matched(self) -> None:
        """``obj.t('foo')`` MUST NOT be picked up (property access)."""
        matches = JS_T_CALL_RE.findall("obj.t('foo.bar')")
        self.assertEqual(matches, [])

    def test_variable_identifier_not_matched(self) -> None:
        """``myT('foo')`` is not one of our wrappers and must be skipped."""
        matches = JS_T_CALL_RE.findall("myT('foo.bar')")
        self.assertEqual(matches, [])

    def test_fallback_helper_lookalikes_not_matched(self) -> None:
        """``tOrFallback`` 只认裸名；属性访问和带前缀的同名都不算。"""
        for call in (
            "obj.tOrFallback('foo.bar')",
            "mytOrFallback('foo.bar')",
            "tOrFallbackX('foo.bar')",
        ):
            with self.subTest(call=call):
                self.assertEqual(JS_T_CALL_RE.findall(call), [])

    def test_prettier_multiline_call_is_matched(self) -> None:
        """Prettier 多行 ``_tl(`` 调用仍须匹配；否则 ``settings.openConfigInIde*`` 会被误报为 dead。"""
        # 准确还原 Prettier 行为：``_tl(`` 后立刻 ``\n`` + 6 空格缩进
        snippet = (
            '_tl(\n  "settings.openConfigInIdeOpened",\n  "Opened with {editor}.",\n)'
        )
        matches = JS_T_CALL_RE.findall(snippet)
        self.assertIn(
            "settings.openConfigInIdeOpened",
            matches,
            "Prettier 多行 _tl(\\n  'key', ...) 必须能被 JS_T_CALL_RE 识别；"
            "否则 4 个 settings.openConfigInIde* key 会重新被误报为 dead。",
        )

    def test_tab_indented_multiline_call_is_matched(self) -> None:
        """ESLint / Biome / Tabs-only 项目可能用 ``\\t`` 缩进而不是空格；
        ``\\s*`` 也必须覆盖 tab，避免再开一道兼容性洞。"""
        snippet = "tl(\n\t'foo.bar',\n\t'fallback'\n)"
        matches = JS_T_CALL_RE.findall(snippet)
        self.assertIn("foo.bar", matches)

    def test_single_line_compact_call_still_matched(self) -> None:
        """正向反向锁：放宽到 ``\\(\\s*`` 不能让旧的紧凑形式失配。"""
        for call in (
            "_tl('a.b.c')",
            'tl("x.y", fallback)',
            "t( 'spaced.inside' )",
        ):
            with self.subTest(call=call):
                matches = JS_T_CALL_RE.findall(call)
                self.assertTrue(matches, f"compact-form regression: {call!r} unmatched")


class TestStripSourceComments(unittest.TestCase):
    """剥注释时须去掉注释里的 ``t('key')`` 示例，且不能把行注释里的 ``/*`` 当成块注释起点。"""

    def test_line_comment_t_call_is_stripped(self) -> None:
        src = "// see t('foo.bar') for the real key\nconst x = 1;"
        out = _strip_source_comments(src)
        self.assertNotIn("t('foo.bar')", out)
        self.assertIn("const x = 1;", out)

    def test_block_comment_t_call_is_stripped(self) -> None:
        src = "/* example: hostT('statusBar.unkown') */\nconst x = 1;"
        out = _strip_source_comments(src)
        self.assertNotIn("hostT('statusBar.unkown')", out)
        self.assertIn("const x = 1;", out)

    def test_real_t_call_outside_comment_survives(self) -> None:
        src = "// note: t('comment.key') is just an example\nbtn.html = t('real.key');"
        out = _strip_source_comments(src)
        # 注释内的不计
        matches = JS_T_CALL_RE.findall(out)
        self.assertNotIn("comment.key", matches)
        # 真代码必须保留
        self.assertIn("real.key", matches)

    def test_line_comment_with_slash_star_does_not_swallow_following_code(self) -> None:
        """行注释里的 ``/*`` 不得让剥注释吞掉后续真实 ``t(...)`` 调用。"""
        src = (
            "// 走 locales/*.json 静态 key 且无参数。详见 docs/i18n.md\n"
            "btn.html = t('status.copied');\n"
            "btn.html = t('status.copyFailed');\n"
        )
        out = _strip_source_comments(src)
        matches = set(JS_T_CALL_RE.findall(out))
        self.assertIn("status.copied", matches, "block-comment-from-line-comment 回归")
        self.assertIn(
            "status.copyFailed", matches, "block-comment-from-line-comment 回归"
        )

    def test_line_offsets_preserved(self) -> None:
        """剥注释必须保留行号，方便上层 ``find()`` 计算 lineno。"""
        src = "line1\n// comment\nline3\n"
        out = _strip_source_comments(src)
        self.assertEqual(out.count("\n"), src.count("\n"))


class TestFlatten(unittest.TestCase):
    def test_flatten_simple(self) -> None:
        self.assertEqual(
            _flatten_keys({"a": {"b": "x", "c": "y"}, "d": "z"}),
            {"a.b", "a.c", "d"},
        )

    def test_flatten_ignores_non_dict_descendants(self) -> None:
        # Arrays / numbers aren't i18n "keys"; flatten should stop at
        # the nearest leaf.
        self.assertEqual(
            _flatten_keys({"a": [1, 2, 3], "b": 7}),
            {"a", "b"},
        )


class TestRustSources(unittest.TestCase):
    """A non-test Rust string literal that equals a key is a use of the key.

    Comments, test code, other crates and literals that are not keys are not."""

    KEYS = {"page.title", "status.done", "settings.name"}
    PAGE = "crates/aiia-ui/src/lib.rs"

    def _used(self, files: dict[str, str]) -> set[str]:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            for name, text in files.items():
                path = root / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(text, encoding="utf-8")
            return _collect_rust_used(self.KEYS, root)

    def test_a_literal_in_a_call_is_a_use(self) -> None:
        src = 'fn a() { say("page.title"); }\n'
        self.assertEqual(self._used({self.PAGE: src}), {"page.title"})

    def test_a_literal_in_a_constant_a_table_or_a_field_is_a_use(self) -> None:
        src = (
            'const KEY: &str = "page.title";\n'
            'const ROWS: [(&str, u8); 1] = [("status.done", 1)];\n'
            'fn a() -> Say { Say::Key { key: "settings.name", params } }\n'
        )
        self.assertEqual(self._used({self.PAGE: src}), self.KEYS)

    def test_a_key_in_a_comment_is_not_a_use(self) -> None:
        src = '// say("page.title")\n/// see "status.done"\n/* "settings.name" */\n'
        self.assertEqual(self._used({self.PAGE: src}), set())

    def test_a_key_in_test_code_is_not_a_use(self) -> None:
        src = '#[cfg(test)]\nmod tests { fn t() { say("page.title"); } }\n'
        self.assertEqual(self._used({self.PAGE: src}), set())

    def test_a_key_in_a_test_file_is_not_a_use(self) -> None:
        files = {
            self.PAGE: "#[cfg(test)]\nmod tests;\n",
            "crates/aiia-ui/src/tests.rs": 'fn t() { say("page.title"); }\n',
            "crates/aiia-ui/src/tests/more.rs": 'fn t() { say("status.done"); }\n',
        }
        self.assertEqual(self._used(files), set())

    def test_a_literal_that_is_not_a_key_is_not_a_use(self) -> None:
        src = 'fn a() { say("page.other"); let s = "page.title and more"; }\n'
        self.assertEqual(self._used({self.PAGE: src}), set())

    def test_the_server_crate_counts_and_another_crate_does_not(self) -> None:
        files = {
            "crates/ai-intervention-agent/src/lib.rs": 'const A: &str = "status.done";\n',
            "crates/other/src/lib.rs": 'const A: &str = "page.title";\n',
        }
        self.assertEqual(self._used(files), {"status.done"})

    def test_a_data_i18n_attribute_in_a_literal_is_a_use(self) -> None:
        src = 'fn a() -> &\'static str { r#"<b data-i18n="status.done">x</b>"# }\n'
        self.assertIn("status.done", self._used({self.PAGE: src}))

    def test_the_page_crates_name_keys_that_no_template_or_script_names(self) -> None:
        """Reading the Rust sources needs the keys of the locale, because a literal is a use
        only when it equals a key. Without them the scan sees the template and the scripts."""
        total = _flatten_keys(
            json.loads((WEB_LOCALES_DIR / "en.json").read_text(encoding="utf-8"))
        )
        without_rust = _collect_web_used()
        with_rust = _collect_web_used(total)
        self.assertLessEqual(without_rust, with_rust)
        self.assertTrue(
            with_rust - without_rust,
            "the Rust sources name no key that the template and the scripts do not",
        )


class TestKeptUnreadKeys(unittest.TestCase):
    """``WEB_KEPT_UNREAD`` names keys that no code reads. An entry must not outlive its reason."""

    @classmethod
    def setUpClass(cls) -> None:
        cls.total = _flatten_keys(
            json.loads((WEB_LOCALES_DIR / "en.json").read_text(encoding="utf-8"))
        )

    def test_every_entry_is_a_key_of_the_locale_and_says_why_it_stays(self) -> None:
        for key, why in WEB_KEPT_UNREAD.items():
            with self.subTest(key=key):
                self.assertTrue(key in self.total, f"{key} is not a key of en.json")
                self.assertTrue(why.strip(), "an entry without a reason")

    def test_no_entry_has_a_reader_again(self) -> None:
        readers = sorted(set(WEB_KEPT_UNREAD) & _collect_web_used(self.total))
        self.assertEqual(
            readers,
            [],
            "code reads these keys now: take them out of WEB_KEPT_UNREAD",
        )


class TestScanReturnsStableShape(unittest.TestCase):
    """Run the real scanner against the committed codebase.

    We don't assert exact orphan counts (those drift intentionally as
    the codebase evolves). We only assert the SHAPE."""

    def test_shape(self) -> None:
        report = scan()
        self.assertIn("web", report)
        self.assertIn("vscode", report)
        for surface in ("web", "vscode"):
            entry = report[surface]
            self.assertIn("orphans", entry)
            self.assertIn("total_keys", entry)
            self.assertIn("used_keys", entry)
            self.assertIsInstance(entry["orphans"], list)
            self.assertIsInstance(entry["total_keys"], int)
            self.assertIsInstance(entry["used_keys"], int)


class TestMainModes(unittest.TestCase):
    """Exit-code contract of ``main(...)``."""

    def test_default_is_warn(self, capsys=None) -> None:
        rc = main([])
        self.assertEqual(rc, 0, "warn mode must never exit non-zero")

    def test_json_is_valid_json(self) -> None:
        import contextlib
        import io

        buf = io.StringIO()
        with contextlib.redirect_stdout(buf):
            rc = main(["--json"])
        self.assertEqual(rc, 0)
        parsed = json.loads(buf.getvalue())
        self.assertIn("web", parsed)
        self.assertIn("vscode", parsed)

    def test_strict_exits_zero_when_no_orphans(self) -> None:
        # The current codebase is orphan-free, so --strict must pass.
        rc = main(["--strict"])
        self.assertEqual(
            rc,
            0,
            "codebase currently has 0 orphans; --strict should exit 0",
        )


if __name__ == "__main__":
    unittest.main()
