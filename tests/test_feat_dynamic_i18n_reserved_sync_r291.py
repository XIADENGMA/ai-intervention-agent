"""动态 i18n key 的两份豁免清单必须一致。

``_classifyFetchError`` 通过 ``t(_classifyFetchError(error))`` 引用 5 个
``status.*`` fetch-error key。静态扫描只认字面量 ``t('...')``，会误报为未引用。

一份清单在 ``tests/test_runtime_behavior.py::TestI18nDeadKeys._PRE_RESERVED_KEYS``
（CI），另一份在 ``scripts/check_i18n_orphan_keys.py::_WEB_RESERVED_DYNAMIC``
（本地 ``--strict``）。两边必须相同，否则 CI 与 CLI 结论会分叉。
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
TEST_FILE = REPO_ROOT / "tests" / "test_runtime_behavior.py"
SCRIPT_FILE = REPO_ROOT / "scripts" / "check_i18n_orphan_keys.py"


def _read(p: Path) -> str:
    return p.read_text(encoding="utf-8")


def _extract_test_reserved_keys() -> set[str]:
    """从 ``test_runtime_behavior.py::TestI18nDeadKeys._PRE_RESERVED_KEYS``
    dict 提取 key 集合（regex 解析，避开 import 副作用）。"""
    src = _read(TEST_FILE)
    # match: "key": frozenset({"web"})  / "key": frozenset({"web", "vscode"})
    pattern = re.compile(r'^\s*"([a-zA-Z][\w.]*)"\s*:\s*frozenset\(', re.MULTILINE)
    # 限定在 _PRE_RESERVED_KEYS 块内（找第一个 PRE_RESERVED_KEYS 出现到下一个
    # 顶级 } 之间）
    start_idx = src.find("_PRE_RESERVED_KEYS: dict")
    if start_idx == -1:
        return set()
    block_end = src.find("\n    }\n", start_idx)
    if block_end == -1:
        return set()
    block = src[start_idx:block_end]
    return set(pattern.findall(block))


def _extract_script_reserved_keys() -> set[str]:
    """从 ``check_i18n_orphan_keys.py::_WEB_RESERVED_DYNAMIC`` set 提取
    key 集合。"""
    src = _read(SCRIPT_FILE)
    start_idx = src.find("_WEB_RESERVED_DYNAMIC: set[str] = {")
    if start_idx == -1:
        return set()
    block_end = src.find("\n    }\n", start_idx)
    if block_end == -1:
        return set()
    block = src[start_idx:block_end]
    # match: "key" 字面值（行内不带 frozenset 包装）
    pattern = re.compile(r'"([a-zA-Z][\w.]*)"')
    return set(pattern.findall(block))


class TestDynamicReservedSyncBetweenTestAndScript(unittest.TestCase):
    """test 和 script 的 dynamic-key 豁免清单必须严格相等（双向 subset）。"""

    def test_test_file_contains_reserved_keys(self) -> None:
        """test 文件至少能解析出一个 dynamic-key。"""
        keys = _extract_test_reserved_keys()
        self.assertGreater(
            len(keys),
            0,
            "_PRE_RESERVED_KEYS regex 解析失败 — 检查 dict 块边界 (起始 / 结束 marker)",
        )

    def test_script_file_contains_reserved_keys(self) -> None:
        """sanity: script 文件能解析出至少 1 个 dynamic-key。"""
        keys = _extract_script_reserved_keys()
        self.assertGreater(
            len(keys),
            0,
            "_WEB_RESERVED_DYNAMIC regex 解析失败 — 检查 set 块边界",
        )

    def test_test_and_script_reserved_sets_identical(self) -> None:
        """两处豁免清单必须完全相等，否则 CI vs CLI 检测结果会 drift。"""
        test_keys = _extract_test_reserved_keys()
        script_keys = _extract_script_reserved_keys()
        only_in_test = test_keys - script_keys
        only_in_script = script_keys - test_keys
        msg_parts = []
        if only_in_test:
            msg_parts.append(
                f"仅在 test ({TEST_FILE.name}) 出现的 key (script 缺豁免，"
                f"CLI 会误报)：{sorted(only_in_test)}"
            )
        if only_in_script:
            msg_parts.append(
                f"仅在 script ({SCRIPT_FILE.name}) 出现的 key (test 缺豁免，"
                f"CI 会误报)：{sorted(only_in_script)}"
            )
        if msg_parts:
            self.fail(
                "test 与 script 的 dynamic i18n key 豁免清单 drift：\n  "
                + "\n  ".join(msg_parts)
                + "\n请同步更新 tests/test_runtime_behavior.py::TestI18nDeadKeys"
                + "._PRE_RESERVED_KEYS 与 scripts/check_i18n_orphan_keys.py"
                + "::_WEB_RESERVED_DYNAMIC。"
            )


class TestFetchErrorKeysExempted(unittest.TestCase):
    """5 个 ``status.*`` fetch-error key 必须在两处豁免清单内。"""

    FETCH_ERROR_KEYS = frozenset(
        {
            "status.networkError",
            "status.networkOffline",
            "status.requestTimeout",
            "status.serverResponseInvalid",
            "status.uiRenderingError",
        }
    )

    def test_all_5_keys_in_test_reserved(self) -> None:
        test_keys = _extract_test_reserved_keys()
        missing = self.FETCH_ERROR_KEYS - test_keys
        self.assertFalse(
            missing,
            f"fetch-error keys 缺失于 test 豁免清单：{sorted(missing)}",
        )

    def test_all_5_keys_in_script_reserved(self) -> None:
        script_keys = _extract_script_reserved_keys()
        missing = self.FETCH_ERROR_KEYS - script_keys
        self.assertFalse(
            missing,
            f"fetch-error keys 缺失于 script 豁免清单：{sorted(missing)}",
        )


class TestMcpToolsDocConstantWhitelistExtended(unittest.TestCase):
    """``test_mcp_tools_doc_consistency`` 的 ALLOWED 白名单必须 import
    ``HEADER_LABEL_MAX_LENGTH`` + ``PLACEHOLDER_MAX_LENGTH`` 而非 hardcode 16/200。"""

    DOC_TEST_FILE = REPO_ROOT / "tests" / "test_mcp_tools_doc_consistency.py"

    def test_imports_task_queue_constants(self) -> None:
        src = _read(self.DOC_TEST_FILE)
        self.assertIn(
            "HEADER_LABEL_MAX_LENGTH",
            src,
            "test_mcp_tools_doc_consistency 必须 import HEADER_LABEL_MAX_LENGTH "
            "(避免 16 hardcode drift)",
        )
        self.assertIn(
            "PLACEHOLDER_MAX_LENGTH",
            src,
            "test_mcp_tools_doc_consistency 必须 import PLACEHOLDER_MAX_LENGTH "
            "(避免 200 hardcode drift)",
        )

    def test_allowed_set_references_constants(self) -> None:
        """ALLOWED set 应通过 ``str(CONST)`` 引用而非 hardcode ``"16"`` / ``"200"``。"""
        src = _read(self.DOC_TEST_FILE)
        self.assertRegex(
            src,
            r"str\(HEADER_LABEL_MAX_LENGTH\)",
            "ALLOWED set 必须包含 str(HEADER_LABEL_MAX_LENGTH) 表达式",
        )
        self.assertRegex(
            src,
            r"str\(PLACEHOLDER_MAX_LENGTH\)",
            "ALLOWED set 必须包含 str(PLACEHOLDER_MAX_LENGTH) 表达式",
        )


if __name__ == "__main__":
    unittest.main()
