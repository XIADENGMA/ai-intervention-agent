"""扩展只通过 Open VSX 与 GitHub Releases VSIX 分发，文档与 workflow 不得再写 VS Code Marketplace。

``release.yml`` 四个 job、无 ``vscode-marketplace`` 与 ``VSCE_PAT``；用户可见文件无 “marketplace” 字样、
无指向本扩展 Marketplace 页的链接；四份 README 说明 VSIX 安装。扫描器自带正负样例防空转。
"""

from __future__ import annotations

import re
from pathlib import Path

import yaml

ROOT = Path(__file__).resolve().parent.parent
RELEASE_WORKFLOW = ROOT / ".github" / "workflows" / "release.yml"
OPEN_VSX_PAGE = "open-vsx.org/extension/xiadengma/ai-intervention-agent"

# 这些文件里不该再出现 "marketplace"：它们是用户、贡献者和发布流程会读到的地方。
CLEAN_FILES = (
    ROOT / "README.md",
    ROOT / "README.zh-CN.md",
    ROOT / "packages" / "vscode" / "README.md",
    ROOT / "packages" / "vscode" / "README.zh-CN.md",
    ROOT / ".github" / "SECURITY.md",
    ROOT / ".github" / "SECURITY.zh-CN.md",
    ROOT / ".github" / "SUPPORT.md",
    ROOT / ".github" / "SUPPORT.zh-CN.md",
    ROOT / ".github" / "ISSUE_TEMPLATE" / "bug_report.yml",
    RELEASE_WORKFLOW,
    ROOT / "docs" / "release-recovery.md",
    ROOT / "docs" / "release-recovery.zh-CN.md",
    ROOT / "docs" / "release-checklist.md",
    ROOT / "docs" / "workflow.md",
    ROOT / "docs" / "workflow.zh-CN.md",
    ROOT / "docs" / "troubleshooting.md",
    ROOT / "docs" / "troubleshooting.zh-CN.md",
    ROOT / "scripts" / "check_tag_push_safety.py",
)

# 这四份 README 都要告诉读者怎么用 VSIX 安装，并指向 Open VSX 上的页面。
README_FILES = (
    ROOT / "README.md",
    ROOT / "README.zh-CN.md",
    ROOT / "packages" / "vscode" / "README.md",
    ROOT / "packages" / "vscode" / "README.zh-CN.md",
)

# 链到本扩展在 Marketplace 上页面的写法（别人家的扩展链接，比如 i18n-ally，不算）。
LISTING_LINK = re.compile(
    r"marketplace\.visualstudio\.com/items\?itemName=xiadengma\.", re.IGNORECASE
)
MARKETPLACE_WORD = re.compile(r"marketplace", re.IGNORECASE)
PUBLISH_TO_MARKETPLACE = re.compile(r"VSCE_PAT|vsce\s+publish", re.IGNORECASE)


def marketplace_mentions(text: str) -> list[str]:
    """文本里每一处 “marketplace” 字样（大小写不论）。"""
    return [m.group(0) for m in MARKETPLACE_WORD.finditer(text)]


def text_files_that_may_link() -> list[Path]:
    """可能放链接的文本：根目录的 md、docs、.github、两个扩展目录的 md 和 package.json、pyproject。"""
    found: list[Path] = [*ROOT.glob("*.md"), ROOT / "pyproject.toml"]
    found += list((ROOT / "docs").rglob("*.md"))
    found += [p for p in (ROOT / ".github").rglob("*") if p.is_file()]
    found += list((ROOT / "packages" / "vscode").glob("*.md"))
    found.append(ROOT / "packages" / "vscode" / "package.json")
    return sorted(set(found))


class TestTheReleaseWorkflowPublishesToOpenVsxOnly:
    def test_the_jobs_are_the_known_ones_and_none_of_them_is_a_marketplace_job(
        self,
    ) -> None:
        jobs = yaml.safe_load(RELEASE_WORKFLOW.read_text(encoding="utf-8"))["jobs"]
        assert set(jobs) == {
            "ci",
            "ui",
            "wheels",
            "build",
            "publish",
            "github-release",
            "open-vsx",
        }

    def test_no_step_publishes_with_vsce_or_reads_vsce_pat(self) -> None:
        text = RELEASE_WORKFLOW.read_text(encoding="utf-8")
        assert PUBLISH_TO_MARKETPLACE.findall(text) == []

    def test_open_vsx_is_still_published_to(self) -> None:
        jobs = yaml.safe_load(RELEASE_WORKFLOW.read_text(encoding="utf-8"))["jobs"]
        commands = "\n".join(step.get("run", "") for step in jobs["open-vsx"]["steps"])
        assert re.search(r"npx --yes ovsx@\S+ publish\b", commands)


class TestNoTextCallsTheExtensionAMarketplaceListing:
    def test_the_files_to_check_exist(self) -> None:
        missing = [str(p.relative_to(ROOT)) for p in CLEAN_FILES if not p.is_file()]
        assert missing == []

    def test_the_word_marketplace_is_not_in_them(self) -> None:
        found = {
            str(path.relative_to(ROOT)): marketplace_mentions(
                path.read_text(encoding="utf-8")
            )
            for path in CLEAN_FILES
        }
        assert {name: hits for name, hits in found.items() if hits} == {}

    def test_the_extension_changelog_header_does_not_name_it(self) -> None:
        # 版本记录里有 1.5.x 时代的历史条目，所以只检查第一个 "## " 之前的说明文字。
        text = (ROOT / "packages" / "vscode" / "CHANGELOG.md").read_text(
            encoding="utf-8"
        )
        header = text.split("\n## ", 1)[0]
        assert marketplace_mentions(header) == []

    def test_no_file_links_to_the_listing(self) -> None:
        files = text_files_that_may_link()
        assert len(files) > 100, "the scan should cover the docs and .github trees"
        linking = [
            str(p.relative_to(ROOT))
            for p in files
            if LISTING_LINK.search(p.read_text(encoding="utf-8", errors="replace"))
        ]
        assert linking == []

    def test_the_checker_finds_the_word_in_any_case(self) -> None:
        assert marketplace_mentions("VS Code Marketplace and the MARKETPLACE") == [
            "Marketplace",
            "MARKETPLACE",
        ]

    def test_the_checker_finds_a_listing_link(self) -> None:
        link = "[x](https://marketplace.visualstudio.com/items?itemName=xiadengma.ai-intervention-agent)"
        assert LISTING_LINK.search(link)

    def test_the_checker_leaves_other_extensions_and_open_vsx_alone(self) -> None:
        other = "https://marketplace.visualstudio.com/items?itemName=Lokalise.i18n-ally"
        assert LISTING_LINK.search(other) is None
        assert marketplace_mentions(f"Open VSX: https://{OPEN_VSX_PAGE}") == []


class TestEveryReadmeSaysHowToInstallTheVsix:
    def test_each_readme_links_the_open_vsx_page_and_names_the_vsix_command(
        self,
    ) -> None:
        lacking = []
        for path in README_FILES:
            text = path.read_text(encoding="utf-8")
            if OPEN_VSX_PAGE not in text or "Install from VSIX" not in text:
                lacking.append(str(path.relative_to(ROOT)))
        assert lacking == []
