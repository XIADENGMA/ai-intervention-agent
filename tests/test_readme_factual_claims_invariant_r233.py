"""README 里的规模数字必须和仓库现状一致。

``README.md`` 和 ``README.zh-CN.md`` 的「同类产品」一节有一段定位说明，里面写了三个
可核对的数字：

1. ``<N>+ tests``：pytest 收集到的测试项数；
2. ``3,600+ subtests``：pytest 输出里报告通过的 ``subTest`` 块数；
3. ``4 个 job`` 的发布流水线：``.github/workflows/release.yml`` 里 ``jobs:`` 的键数。

数字不检查就会悄悄过期，所以这里锁住三件事：

- 下限：README 写的「N+」不能高于实际值。删测试把实际值拉到声明之下就失败。
- 滞后：实际值超过声明的部分不能大于 ``MAX_LAG_TESTS`` / ``MAX_LAG_SUBTESTS``，
  超出就要刷新 README。这个容差允许日常增长，又会在发版复核时提醒。
- 发布 job 数必须相等。job 可以增加也可以合并，所以只能比对相等。

英文和中文 README 的三个数字必须相同。

不检查的内容：相关项目的 star 数（上游自己变化，由另一个测试负责）、版本号（别处已锁）、
文字描述的功能（太主观，无法静态检查）。
"""

from __future__ import annotations

import re
import shutil
import subprocess
import sys
import unittest
from pathlib import Path

import yaml

REPO_ROOT = Path(__file__).resolve().parent.parent
README_EN = REPO_ROOT / "README.md"
README_ZH = REPO_ROOT / "README.zh-CN.md"
RELEASE_WORKFLOW = REPO_ROOT / ".github" / "workflows" / "release.yml"

MAX_LAG_TESTS = 500
MAX_LAG_SUBTESTS = 200


def _read(path: Path) -> str:
    return path.read_text(encoding="utf-8")


def _extract_test_count_claim(readme: str) -> int:
    # 1-2 位数字 + 可选千分位逗号 + 至少 3 位：``9,700`` 和 ``10,200`` 都认
    # （测试总数过万后原来的单位数写法会把 ``10,200+`` 读成 ``200``）。
    match = re.search(
        r"([0-9]{1,2},?[0-9]{3,})\+\s*(?:tests|测试)",
        readme,
    )
    assert match is not None, (
        "cannot find '<NNNN>+ tests' / '<NNNN>+ 测试' claim in README; "
        "if positioning paragraph was rewritten, update this regex."
    )
    return int(match.group(1).replace(",", ""))


def _extract_subtest_count_claim(readme: str) -> int:
    # Accepts "~NNN subtests" or "N,NNN+ subtests".
    match = re.search(
        r"(?:~([0-9]+)|([0-9]{1,2},?[0-9]{3,})\+)\s*subtests",
        readme,
    )
    assert match is not None, (
        "cannot find '~NNN subtests' / 'N,NNN+ subtests' claim in "
        "README; if positioning paragraph was rewritten, update this regex."
    )
    raw = match.group(1) or match.group(2)
    return int(raw.replace(",", ""))


def _extract_release_job_count_claim(readme: str) -> int:
    match = re.search(
        r"([0-9]+)[\s-]*(?:job|个 job)",
        readme,
    )
    assert match is not None, (
        "cannot find '<N>-job release pipeline' / '<N> 个 job' claim in README."
    )
    return int(match.group(1))


def _count_release_workflow_jobs() -> int:
    raw = _read(RELEASE_WORKFLOW)
    data = yaml.safe_load(raw)
    jobs = data.get("jobs", {})
    return len(jobs)


def _build_pytest_collect_cmd() -> list[str]:
    """Use ``uv run --frozen pytest`` when ``uv`` is on PATH; else ``python -m pytest``.

    ``--frozen`` stops ``uv`` from re-locking. Without it, a package index other than the one in
    ``uv.lock`` (a mirror, for example) makes a test run rewrite ``uv.lock``.
    """
    if shutil.which("uv") is not None:
        return ["uv", "run", "--frozen", "pytest", "--collect-only", "-q"]
    return [sys.executable, "-m", "pytest", "--collect-only", "-q"]


def _collect_pytest_test_count() -> int:
    """Run ``pytest --collect-only -q`` to count tests."""
    result = subprocess.run(
        _build_pytest_collect_cmd(),
        cwd=REPO_ROOT,
        capture_output=True,
        text=True,
        timeout=120,
        check=False,
    )
    output = result.stdout + result.stderr
    match = re.search(r"^(\d+) tests collected", output, re.MULTILINE)
    if match is None:
        raise AssertionError(
            f"Failed to parse pytest collect output:\n{output[-2000:]}"
        )
    return int(match.group(1))


def _estimate_subtest_run_count() -> int:
    """Estimate runtime ``subTest()`` runs as call sites times ``HEURISTIC_LOOP_FACTOR``.

    Recalibrate the factor from CI "N subtests passed" divided by call-site count
    when the estimate drifts. ``MAX_LAG_SUBTESTS`` allows slack on the README claim.
    """
    HEURISTIC_LOOP_FACTOR = 14
    tests_dir = REPO_ROOT / "tests"
    total = 0
    for entry in tests_dir.iterdir():
        if not entry.is_file() or not entry.name.endswith(".py"):
            continue
        text = entry.read_text(encoding="utf-8")
        total += len(re.findall(r"\bsubTest\s*\(", text))
    return total * HEURISTIC_LOOP_FACTOR


class TestReleaseJobCountMatches(unittest.TestCase):
    def test_en_readme_claim_matches_release_yml(self) -> None:
        claim = _extract_release_job_count_claim(_read(README_EN))
        actual = _count_release_workflow_jobs()
        self.assertEqual(
            claim,
            actual,
            (
                f"README.md claims {claim}-job release pipeline "
                f"but .github/workflows/release.yml has {actual} jobs. Update the "
                "README positioning paragraph OR check whether a workflow job "
                "was added/removed accidentally."
            ),
        )

    def test_zh_readme_claim_matches_release_yml(self) -> None:
        claim = _extract_release_job_count_claim(_read(README_ZH))
        actual = _count_release_workflow_jobs()
        self.assertEqual(claim, actual)


class TestTestCountClaimLowerBound(unittest.TestCase):
    def test_en_readme_claim_not_above_reality(self) -> None:
        claim = _extract_test_count_claim(_read(README_EN))
        actual = _collect_pytest_test_count()
        self.assertLessEqual(
            claim,
            actual,
            (
                f"README.md claims '{claim}+ tests' but only "
                f"{actual} tests collected. Either README is overstating "
                "(misleading) or tests were deleted. Investigate."
            ),
        )

    def test_zh_readme_claim_not_above_reality(self) -> None:
        claim = _extract_test_count_claim(_read(README_ZH))
        actual = _collect_pytest_test_count()
        self.assertLessEqual(claim, actual)


class TestTestCountClaimNotTooStale(unittest.TestCase):
    def test_en_readme_claim_within_lag_threshold(self) -> None:
        claim = _extract_test_count_claim(_read(README_EN))
        actual = _collect_pytest_test_count()
        lag = actual - claim
        self.assertLessEqual(
            lag,
            MAX_LAG_TESTS,
            (
                f"README.md test-count claim ({claim}+) lags "
                f"actual ({actual}) by {lag}, exceeding MAX_LAG_TESTS = "
                f"{MAX_LAG_TESTS}. Bump the README's '{claim:,}+ tests' floor "
                f"to roughly '{(actual // 100) * 100:,}+ tests' in both EN + "
                "zh-CN."
            ),
        )

    def test_zh_readme_claim_within_lag_threshold(self) -> None:
        claim = _extract_test_count_claim(_read(README_ZH))
        actual = _collect_pytest_test_count()
        lag = actual - claim
        self.assertLessEqual(lag, MAX_LAG_TESTS)


class TestSubtestCountClaimNotTooStale(unittest.TestCase):
    def test_en_readme_subtest_claim_within_lag_threshold(self) -> None:
        claim = _extract_subtest_count_claim(_read(README_EN))
        actual_est = _estimate_subtest_run_count()
        diff = abs(actual_est - claim)
        self.assertLessEqual(
            diff,
            MAX_LAG_SUBTESTS,
            (
                f"README subtest claim (~{claim}) differs "
                f"from heuristic-estimated runtime subTest count ({actual_est}) "
                f"by {diff}, exceeding MAX_LAG_SUBTESTS = {MAX_LAG_SUBTESTS}. "
                "Refresh the '~NNN subtests' string in both EN + zh-CN "
                "READMEs (run `uv run pytest tests/ -q` to read the "
                "'NNN subtests passed' line)."
            ),
        )

    def test_zh_readme_subtest_claim_within_lag_threshold(self) -> None:
        claim = _extract_subtest_count_claim(_read(README_ZH))
        actual_est = _estimate_subtest_run_count()
        diff = abs(actual_est - claim)
        self.assertLessEqual(diff, MAX_LAG_SUBTESTS)


class TestBilingualClaimParity(unittest.TestCase):
    def test_test_count_matches_across_locales(self) -> None:
        self.assertEqual(
            _extract_test_count_claim(_read(README_EN)),
            _extract_test_count_claim(_read(README_ZH)),
            (
                "EN and zh-CN README must claim the same "
                "test count floor. Update both when refreshing."
            ),
        )

    def test_subtest_count_matches_across_locales(self) -> None:
        self.assertEqual(
            _extract_subtest_count_claim(_read(README_EN)),
            _extract_subtest_count_claim(_read(README_ZH)),
        )

    def test_release_job_count_matches_across_locales(self) -> None:
        self.assertEqual(
            _extract_release_job_count_claim(_read(README_EN)),
            _extract_release_job_count_claim(_read(README_ZH)),
        )


if __name__ == "__main__":
    unittest.main()
