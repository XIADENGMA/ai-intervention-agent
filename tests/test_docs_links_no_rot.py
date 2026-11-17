"""仓库内 markdown 相对链接必须指向真实文件。

扫描仓库根、``docs/``、``.github/``、``packages/vscode/``、``scripts/`` 下的 ``*.md``，
用 ``[label](target)`` 提取 target，跳过外链、fragment、``javascript:`` 和空目标，对其余本地
路径做 ``resolve()`` 存在性检查。失败报告 md 文件、行号与 target。
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent

# Markdown link 提取：``[label](target)``，不含 ``![alt](src)`` image link。
# 用 negative-lookbehind ``(?<!!)`` 排除 ``!`` 前缀的图片语法。
_MD_LINK_RE = re.compile(r"(?<!!)\[(?P<label>[^\]]*)\]\((?P<target>[^)]+)\)")

# 剥掉 inline code，避免 ``[label](./xxx.md)`` 占位符被当成真实 link。
# Markdown 渲染时反引号内不解析 link；line-by-line 扫描须先去掉 `` `...` `` 与 `` ``...`` ``。
# 实现：``(`{2}.+?`{2}|`[^`]+?`)`` 优先双反引号段，再匹配单反引号段。
_INLINE_CODE_RE = re.compile(r"`{2}.+?`{2}|`[^`]+?`")

# 不需要 fs 校验的 link target 前缀
_EXTERNAL_PREFIXES: tuple[str, ...] = (
    "http://",
    "https://",
    "mailto:",
    "javascript:",
    "tel:",
    "ftp://",
)

# 扫描根目录下哪些子目录的 md
_SCAN_DIRS: tuple[str, ...] = (
    ".",  # 仓库根：README.md / CHANGELOG.md / TODO.md
    "docs",
    ".github",
    "packages/vscode",
    "scripts",
)

# 跳过的目录（即便落在 _SCAN_DIRS 子树里也不扫）
_SKIP_DIRS: tuple[str, ...] = (
    "node_modules",
    ".venv",
    ".pytest_cache",
    "__pycache__",
    ".git",
    "dist",
    "build",
    "out",
    ".cache",
    ".vscode-test",  # VS Code test runtime download，第三方 README，不归本仓库管
)

# Path 形态启发式：target 必须像「文件路径 / 目录」才校验。这样可以排除
# CHANGELOG / docs 中嵌入的正则字面量被 ``[label](pattern)`` 误识别的
# false positive（比如：```\(['"]([a-zA-Z][a-zA-Z0-9_.]+)['"]\s*[,)]```
# 在 markdown 渲染里是字面 regex，不是链接）。
#
# 校验条件：target 包含 ``/`` （明显是路径）OR 以下列扩展名结尾。
_PATH_LIKE_EXT_RE = re.compile(
    r"\.(?:md|html|json|yaml|yml|toml|txt|py|js|mjs|ts|tsx|css|svg|png|jpg|jpeg|"
    r"gif|webp|ico|webmanifest|wav|mp3|lottie|woff|woff2|ttf|zip|tar|gz)$",
    re.IGNORECASE,
)


def _looks_like_path(target: str) -> bool:
    """target 形态像路径才算需要 fs 校验的 link。"""
    cleaned = target.split("#", 1)[0].split("?", 1)[0].strip()
    if not cleaned:
        return False
    if "/" in cleaned:
        return True
    # 单一文件名形态（同目录）：要求扩展名落在白名单里
    return bool(_PATH_LIKE_EXT_RE.search(cleaned))


def _collect_md_files() -> list[Path]:
    """收集所有需要扫描的 ``*.md`` 文件。"""
    md_files: list[Path] = []
    for scan_dir in _SCAN_DIRS:
        scan_root = REPO_ROOT / scan_dir
        if not scan_root.exists():
            continue
        if scan_dir == ".":
            # 顶层只扫 1 层（不递归到 docs/api 等已经被显式扫的子树）
            md_files.extend(p for p in scan_root.glob("*.md") if p.is_file())
        else:
            for p in scan_root.rglob("*.md"):
                if not p.is_file():
                    continue
                if any(skip in p.parts for skip in _SKIP_DIRS):
                    continue
                md_files.append(p)
    # 去重 + 稳定排序
    return sorted(set(md_files))


def _extract_local_targets(md_file: Path) -> list[tuple[int, str]]:
    """提取需要 fs 校验的 ``(line_no, target)``。

    跳过外链、fragment、非路径目标，以及 fence 与 inline code 里的 link 形字符串。
    """
    targets: list[tuple[int, str]] = []
    text = md_file.read_text(encoding="utf-8")
    in_fence = False  # 状态机：当前是否在 fenced code block 内
    for line_no, raw_line in enumerate(text.splitlines(), start=1):
        # fenced code：以 ``` 开头的行切换 in_fence（允许语言标签）
        stripped = raw_line.lstrip()
        if stripped.startswith("```"):
            in_fence = not in_fence
            continue
        if in_fence:
            continue
        # 行内 inline code 剥掉（``...``），这样 ``[label](./xxx.md)`` 这种
        # 占位符整体被反引号包裹时不会进 _MD_LINK_RE。
        line = _INLINE_CODE_RE.sub("", raw_line)
        for match in _MD_LINK_RE.finditer(line):
            target = match.group("target").strip()
            if not target:
                continue
            if target.startswith("#"):
                continue
            if target.lower().startswith(_EXTERNAL_PREFIXES):
                continue
            if not _looks_like_path(target):
                continue
            targets.append((line_no, target))
    return targets


def _resolve_target(md_file: Path, target: str) -> Path:
    """把 target 解析成绝对路径（去掉 ``?query`` 和 ``#fragment``）。"""
    # 切掉 fragment / query；fragment 可能含编码后的字符，本测试不验
    # anchor 内的 heading 是否真的存在（成本/收益不划算）。
    cleaned = target.split("#", 1)[0].split("?", 1)[0]
    if not cleaned:
        # 纯 fragment（``#section``）已经在调用方过滤
        return md_file
    if cleaned.startswith("/"):
        # 绝对路径：相对仓库根
        return (REPO_ROOT / cleaned.lstrip("/")).resolve()
    return (md_file.parent / cleaned).resolve()


class TestDocsLinksDoNotRot(unittest.TestCase):
    """所有 ``[...](path)`` 相对链接都必须命中存在的文件 / 目录。

    用一个 super-test 收集全部漂移点再一次性 fail，避免 fix 一处又出
    一处反复 CI red 浪费 reviewer 时间。失败信息按 ``md_file:line``
    分组。
    """

    def test_no_broken_relative_links_in_md(self) -> None:
        broken: list[str] = []
        md_files = _collect_md_files()
        self.assertGreater(
            len(md_files),
            5,
            "扫描到的 md 文件数过少，怀疑 _SCAN_DIRS / _SKIP_DIRS 被改坏",
        )
        for md_file in md_files:
            for line_no, target in _extract_local_targets(md_file):
                resolved = _resolve_target(md_file, target)
                if resolved.exists():
                    continue
                rel_md = md_file.relative_to(REPO_ROOT)
                broken.append(f"{rel_md}:{line_no} → {target}")
        if broken:
            joined = "\n  ".join(broken)
            self.fail(
                f"发现 {len(broken)} 条 broken markdown 链接：\n  {joined}\n\n"
                f"修复方法：核对每个 target 的实际路径；如果是已重命名 / "
                f"已删除文件，更新 md 引用或保留一个 stub 重定向。"
            )

    def test_inline_code_link_is_ignored(self) -> None:
        """inline code 内的 ``[label](./xxx.md)`` 不检查。

        否则 CHANGELOG 里的占位示例会被误报 broken link。
        """
        import tempfile

        with tempfile.TemporaryDirectory() as tmp:
            tmp_md = Path(tmp) / "test_inline_code.md"
            tmp_md.write_text(
                "Examples of fake links inside inline code:\n"
                "* `[demo](./nonexistent.md)` — should NOT be checked\n"
                "* `[xxx](./xxx.zh-CN.md)` — should NOT be checked either\n",
                encoding="utf-8",
            )
            targets = _extract_local_targets(tmp_md)
        self.assertEqual(
            targets,
            [],
            "inline code 内的 markdown 链接占位符不应进入校验队列",
        )

    def test_double_backtick_inline_code_is_ignored(self) -> None:
        """双反引号 inline code 里的 link 形字符串同样剥掉。"""
        import tempfile

        with tempfile.TemporaryDirectory() as tmp:
            tmp_md = Path(tmp) / "test_double_backtick.md"
            tmp_md.write_text(
                "示例：``[demo](./nonexistent.md)`` —— 双反引号 inline code\n"
                "再来一行：``[xxx](./xxx.zh-CN.md)`` —— 也应该被忽略\n",
                encoding="utf-8",
            )
            targets = _extract_local_targets(tmp_md)
        self.assertEqual(
            targets,
            [],
            "双反引号 inline code 内的 markdown 链接占位符不应进入校验队列",
        )

    def test_fenced_code_block_link_is_ignored(self) -> None:
        """fence 内的 link 形字符串不检查。"""
        import tempfile

        with tempfile.TemporaryDirectory() as tmp:
            tmp_md = Path(tmp) / "test_fenced_code.md"
            tmp_md.write_text(
                "Real link: [README](./README.md)\n"
                "Fenced example:\n"
                "```\n"
                "[demo](./nonexistent.md)\n"
                "[other](./also-nonexistent.zh-CN.md)\n"
                "```\n"
                "More prose here.\n",
                encoding="utf-8",
            )
            targets = _extract_local_targets(tmp_md)
        # 只有 fence 外的 [README](./README.md) 应被提取
        self.assertEqual(
            [t for _, t in targets],
            ["./README.md"],
            "fenced code block 内的 markdown 链接占位符不应进入校验队列",
        )

    def test_real_link_outside_inline_code_is_still_checked(self) -> None:
        """剥 inline code 后，同段真实链接仍要检查。"""
        import tempfile

        with tempfile.TemporaryDirectory() as tmp:
            tmp_md = Path(tmp) / "test_mixed.md"
            tmp_md.write_text(
                "Example: real link [README](./README.md) coexists with "
                "`[demo](./nonexistent.md)` placeholder on the same line.\n",
                encoding="utf-8",
            )
            targets = _extract_local_targets(tmp_md)
        self.assertEqual(
            [t for _, t in targets],
            ["./README.md"],
            "剥 inline code 后真实 link 仍应被提取",
        )

    def test_scan_covers_at_least_known_files(self) -> None:
        """白名单关键文档必须被扫到，防止 _SCAN_DIRS 配置漂移。"""
        md_files = _collect_md_files()
        rels = {p.relative_to(REPO_ROOT).as_posix() for p in md_files}
        must_cover = (
            "README.md",
            "README.zh-CN.md",
            "CHANGELOG.md",
            "docs/README.md",
            "docs/configuration.md",
            "docs/troubleshooting.md",
            "docs/api/index.md",
            "docs/api.zh-CN/index.md",
            "docs/workflow.md",
            # ``docs/noise-levels`` EN/zh-CN 成对存在
            "docs/noise-levels.md",
            "docs/noise-levels.zh-CN.md",
            # ``.github/`` governance 文档 EN/zh-CN 成对存在
            ".github/SECURITY.md",
            ".github/SECURITY.zh-CN.md",
            ".github/CONTRIBUTING.md",
            ".github/CONTRIBUTING.zh-CN.md",
            ".github/CODE_OF_CONDUCT.md",
            ".github/CODE_OF_CONDUCT.zh-CN.md",
            ".github/SUPPORT.md",
            ".github/SUPPORT.zh-CN.md",
            ".github/PULL_REQUEST_TEMPLATE.md",
            ".github/PULL_REQUEST_TEMPLATE.zh-CN.md",
        )
        missing = [name for name in must_cover if name not in rels]
        self.assertEqual(
            missing,
            [],
            f"以下关键 md 文件未被扫到（需要更新 _SCAN_DIRS 或确认文件存在）: {missing}",
        )


if __name__ == "__main__":
    unittest.main()
