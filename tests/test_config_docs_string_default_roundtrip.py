r"""配置文档表格中的 string 默认值须能原样贴入 ``config.toml`` 并解析为
``config.toml.default`` 中的真实值。

用 TOML 解析对比 doc Default 列字面与模板默认值；只测 string 列，跳过非字面
占位。中英文 doc 都测。``feedback.prompt_suffix`` 须以真换行 ``0x0A`` 开头。
"""

from __future__ import annotations

import re
import tomllib
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
TOML_TEMPLATE = REPO_ROOT / "config.toml.default"
DOC_PATHS = {
    "en": REPO_ROOT / "docs" / "configuration.md",
    "zh-CN": REPO_ROOT / "docs" / "configuration.zh-CN.md",
}

# ``### `name``` 或 ``### `name`（说明）`` 都接受。
SECTION_HEADING_RE = re.compile(
    r"^###\s+`([a-z_]+)`(?:\s*[（(].*?[）)])?\s*$", re.MULTILINE
)
# 表格行：``| `key` | type | default | notes |``，要求 default 列是带反引号的字符串字面。
# 字面里没有反引号时用一对单反引号包；字面里有反引号（``prompt_suffix`` 写了 MCP 服务器名
# ``ai-intervention-agent``）时按 Markdown 的规则用两个反引号包，否则代码段会在第一个反引号处结束。
ROW_WITH_STRING_DEFAULT_RE = re.compile(
    r"^\|\s*`([a-z_][a-z0-9_]*)`\s*\|\s*string[^|]*\|\s*"
    r"(?:`(\"[^`]*\")`|``(\"(?:(?!``).)*\")``)",
    re.MULTILINE,
)


def _toml_section_keys() -> dict[tuple[str, str], object]:
    """``{(section, key): default_value}`` 来自 ``config.toml.default``。"""
    data = tomllib.loads(TOML_TEMPLATE.read_text(encoding="utf-8"))
    out: dict[tuple[str, str], object] = {}
    for sec, body in data.items():
        if isinstance(body, dict):
            for k, v in body.items():
                out[(sec, k)] = v
    return out


def _parse_doc_string_defaults(doc_path: Path) -> dict[tuple[str, str], str]:
    """从配置 doc 的表格抓 string 默认值字面（含两侧的 ``"..."``）。

    返回 ``{(section, key): doc_default_literal}``，只收集类型列写 ``string``
    且 default 列为反引号包裹双引号字面的行。
    """
    text = doc_path.read_text(encoding="utf-8")
    out: dict[tuple[str, str], str] = {}
    cur_sec: str | None = None
    for line in text.splitlines():
        m = SECTION_HEADING_RE.match(line)
        if m:
            cur_sec = m.group(1)
            continue
        if cur_sec is None:
            continue
        rm = ROW_WITH_STRING_DEFAULT_RE.match(line)
        if rm:
            out[(cur_sec, rm.group(1))] = rm.group(2) or rm.group(3)
    return out


class TestConfigDocsStringDefaultRoundtrip(unittest.TestCase):
    """主断言：doc 表格写的 string 默认值用户原样复制粘贴到 ``config.toml``
    解析后必须等于 ``config.toml.default`` 真实默认值。"""

    def setUp(self) -> None:
        self.toml_defaults = _toml_section_keys()

    def _roundtrip(self, doc_literal: str) -> tuple[bool, object]:
        """模拟用户把 doc 表格 Default 列字面贴到 ``config.toml``：``key = <literal>``。

        返回 (parsed_ok, parsed_value)。解析失败返回 (False, error_str)。
        """
        try:
            parsed = tomllib.loads(f"k = {doc_literal}")
            return True, parsed["k"]
        except Exception as e:
            return False, str(e)

    def test_doc_string_defaults_roundtrip_to_template(self) -> None:
        drifts: list[str] = []
        for lang, doc_path in DOC_PATHS.items():
            doc_defaults = _parse_doc_string_defaults(doc_path)
            for (sec, key), doc_lit in doc_defaults.items():
                if (sec, key) not in self.toml_defaults:
                    # ``test_config_docs_parity`` 已经守 key 集合一致，这里
                    # 跳过避免重复抛错制造噪声。
                    continue
                tval = self.toml_defaults[(sec, key)]
                if not isinstance(tval, str):
                    # 模板里不是字符串（被人改过类型？），交给
                    # ``test_config_defaults_consistency`` / pydantic 报。
                    continue
                ok, parsed = self._roundtrip(doc_lit)
                if not ok:
                    drifts.append(
                        f"  [{lang}] {sec}.{key}: doc Default 写的 {doc_lit!r} 不是合法 TOML 字面 (err: {parsed})"
                    )
                    continue
                if parsed != tval:
                    drifts.append(
                        f"  [{lang}] {sec}.{key}:\n"
                        f"     doc Default = {doc_lit} → parsed {parsed!r}\n"
                        f"     toml 实际值 = {tval!r}\n"
                        f"     用户照 doc 复制粘贴会得到错误默认值"
                    )
        if drifts:
            lines = [
                "docs/configuration*.md 表格 Default 列字符串值与 config.toml.default "
                "TOML-roundtrip 不一致（用户照 doc 复制粘贴会改变行为）：",
                *drifts,
            ]
            self.fail("\n".join(lines))

    def test_prompt_suffix_doc_roundtrips_to_real_newline(self) -> None:
        """``feedback.prompt_suffix`` 默认值须以真换行 ``0x0A`` 开头，非字面 ``\\n``。"""
        tval = self.toml_defaults.get(("feedback", "prompt_suffix"))
        self.assertIsNotNone(
            tval, "config.toml.default 缺少 feedback.prompt_suffix 默认值"
        )
        assert isinstance(tval, str)
        self.assertTrue(
            tval.startswith("\n"),
            f"feedback.prompt_suffix 默认值首字符应为换行符 0x0A，实际首字符 ord={ord(tval[0])}",
        )
        # 双语 doc 表格里的 Default 列字面（带 ``"..."`` 包裹）解析后必须等于 tval
        for lang, doc_path in DOC_PATHS.items():
            doc_defaults = _parse_doc_string_defaults(doc_path)
            doc_lit = doc_defaults.get(("feedback", "prompt_suffix"))
            self.assertIsNotNone(
                doc_lit,
                f"[{lang}] {doc_path.name} 缺少 feedback.prompt_suffix 表格行",
            )
            assert doc_lit is not None
            parsed = tomllib.loads(f"k = {doc_lit}")["k"]
            self.assertEqual(
                parsed,
                tval,
                f"[{lang}] {doc_path.name} 中 feedback.prompt_suffix 的 doc Default "
                f"({doc_lit}) 解析后 = {parsed!r}，与 toml 实际值 {tval!r} 不一致",
            )


if __name__ == "__main__":
    unittest.main()
