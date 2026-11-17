"""Release-check CVE gate docs stay wired to Makefile, README, and playbooks."""

from __future__ import annotations

import sys
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
if str(REPO_ROOT) not in sys.path:
    sys.path.insert(0, str(REPO_ROOT))


class TestMakefileReleaseCheckCveTarget(unittest.TestCase):
    """`make release-check-cve` exists and passes `--check-cve`."""

    def setUp(self) -> None:
        self.makefile = (REPO_ROOT / "Makefile").read_text(encoding="utf-8")

    def test_target_declared_in_phony(self) -> None:
        phony_lines = [
            line for line in self.makefile.splitlines() if line.startswith(".PHONY:")
        ]
        joined = " ".join(phony_lines)
        self.assertIn(
            "release-check-cve",
            joined,
            ".PHONY 列必须声明 release-check-cve target",
        )

    def test_target_body_invokes_check_cve_flag(self) -> None:
        idx = self.makefile.find("release-check-cve:")
        self.assertGreater(idx, 0, "找不到 release-check-cve target 定义")
        following = self.makefile[idx : idx + 600]
        self.assertIn(
            "--check-cve",
            following,
            "release-check-cve target 必须传 --check-cve flag",
        )
        self.assertIn(
            "check_tag_push_safety.py",
            following,
            "release-check-cve target 必须指向 check_tag_push_safety.py",
        )

    def test_help_lists_release_check_cve(self) -> None:
        self.assertIn(
            "release-check-cve",
            self.makefile,
            "Makefile 的 help 必须列出 release-check-cve 让用户能发现",
        )


class TestScriptsReadmeDescribesCveGate(unittest.TestCase):
    """scripts/README.md documents the Dependabot CVE opt-in gate."""

    def setUp(self) -> None:
        self.readme = (REPO_ROOT / "scripts" / "README.md").read_text(encoding="utf-8")
        start = self.readme.find("check_tag_push_safety.py")
        self.assertGreater(start, -1)
        self.entry = self.readme[start : start + 1200]

    def test_mentions_check_cve_flag(self) -> None:
        self.assertIn("--check-cve", self.entry)

    def test_mentions_dependabot_alerts_api(self) -> None:
        self.assertRegex(
            self.entry,
            r"dependabot/alerts",
            "README 应说明 CVE gate 查询 Dependabot alerts",
        )

    def test_mentions_default_severity_failure(self) -> None:
        lowered = self.entry.lower()
        self.assertIn("critical", lowered)
        self.assertIn("high", lowered)


class TestReleaseRecoveryBilingualSync(unittest.TestCase):
    """Release recovery playbooks mention the CVE shortcut and flag."""

    def setUp(self) -> None:
        self.en = (REPO_ROOT / "docs" / "release-recovery.md").read_text(
            encoding="utf-8"
        )
        self.zh = (REPO_ROOT / "docs" / "release-recovery.zh-CN.md").read_text(
            encoding="utf-8"
        )

    def test_english_mentions_cve_gate(self) -> None:
        for needle in ("--check-cve", "release-check-cve"):
            self.assertIn(
                needle,
                self.en,
                f"docs/release-recovery.md 必须提到 {needle}",
            )

    def test_chinese_mentions_cve_gate(self) -> None:
        for needle in ("--check-cve", "release-check-cve"):
            self.assertIn(
                needle,
                self.zh,
                f"docs/release-recovery.zh-CN.md 必须提到 {needle}",
            )


if __name__ == "__main__":
    unittest.main()
