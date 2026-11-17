"""Production ``static/`` 树里符合条件的文件须有 ``.gz`` / ``.br`` 副本。

Unit tests use ``tmp_path``; this file checks real ``src/ai_intervention_agent/static/``
artifacts: gzip always, brotli when available, sizes shrink, decompress matches
source, ``DEFAULT_TARGET_DIRS`` registered, ``precompress_static.py --check``
exit 0 on production assets.
"""

from __future__ import annotations

import gzip
import subprocess
import sys
import unittest
from collections.abc import Iterator
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
if str(REPO_ROOT) not in sys.path:
    sys.path.insert(0, str(REPO_ROOT))

from scripts.precompress_static import (
    BROTLI_AVAILABLE,
    DEFAULT_TARGET_DIRS,
    MIN_SIZE_BYTES,
    SKIP_EXTENSIONS,
)


def _iter_production_sources() -> Iterator[Path]:
    """遍历 production target dirs, yield 每个符合预压缩条件的源文件。

    条件：文件存在 + 大小 ≥ MIN_SIZE_BYTES + 扩展名不在 SKIP_EXTENSIONS。
    """
    for d in DEFAULT_TARGET_DIRS:
        if not d.is_dir():
            continue
        for f in d.iterdir():
            if not f.is_file():
                continue
            if f.suffix.lower() in SKIP_EXTENSIONS:
                continue
            try:
                size = f.stat().st_size
            except OSError:
                continue
            if size < MIN_SIZE_BYTES:
                continue
            yield f


# ---------------------------------------------------------------------------
# 1. Production .gz completeness invariant
# ---------------------------------------------------------------------------


class TestProductionGzipCompleteness(unittest.TestCase):
    """每个符合条件的生产源文件须有 .gz 副本、体积小于原文件、反解一致。"""

    def setUp(self) -> None:
        self.sources = list(_iter_production_sources())
        # 防止 sources 列表为空（target dirs 整个被删 / refactor 改名）
        # 时本 test 误"trivially pass"。
        self.assertGreater(
            len(self.sources),
            0,
            "production target dirs 必有至少一个符合预压缩条件的源文件; "
            "为 0 暗示 DEFAULT_TARGET_DIRS 路径漂移或目录全空 — 检查 "
            "src/ai_intervention_agent/static/{css,js,locales,lottie}",
        )

    def test_every_source_has_gz_sibling(self) -> None:
        """每个 source 必有 ``<source>.gz`` sibling."""
        missing = [
            str(s.relative_to(REPO_ROOT))
            for s in self.sources
            if not s.with_suffix(s.suffix + ".gz").is_file()
        ]
        self.assertEqual(
            missing,
            [],
            f"{len(missing)} production sources 缺 .gz 副本: {missing[:5]}"
            "...; 跑 `uv run python scripts/precompress_static.py` 生成",
        )

    def test_every_gz_smaller_than_source(self) -> None:
        """每个 .gz 体积必小于原 source（否则 precompress 不该写出来）。"""
        bloated = []
        for s in self.sources:
            gz = s.with_suffix(s.suffix + ".gz")
            if not gz.is_file():
                continue
            if gz.stat().st_size >= s.stat().st_size:
                bloated.append(
                    (
                        str(s.relative_to(REPO_ROOT)),
                        s.stat().st_size,
                        gz.stat().st_size,
                    )
                )
        self.assertEqual(
            bloated,
            [],
            "以下 .gz 体积 ≥ 原 source — precompress 反检 (skipped_no_gain) "
            f"被绕过，应当重新跑 precompress: {bloated[:3]}",
        )

    def test_gz_decompress_byte_equal_to_source(self) -> None:
        """.gz 反解须 byte-equal 原文件（采样 5 个，非全量）。"""
        sampled = self.sources[:5]
        for s in sampled:
            gz = s.with_suffix(s.suffix + ".gz")
            if not gz.is_file():
                continue
            with self.subTest(source=str(s.relative_to(REPO_ROOT))):
                raw_expected = s.read_bytes()
                with gzip.open(gz, "rb") as fh:
                    raw_actual = fh.read()
                self.assertEqual(
                    raw_expected,
                    raw_actual,
                    f".gz stale: {s} 解压后 ≠ 原文件 — 跑 precompress 重新生成",
                )


# ---------------------------------------------------------------------------
# 2. Production .br completeness invariant (brotli optional)
# ---------------------------------------------------------------------------


@unittest.skipUnless(
    BROTLI_AVAILABLE, "brotli package not installed; skip the brotli invariant"
)
class TestProductionBrotliCompleteness(unittest.TestCase):
    """每个符合条件的生产源文件须有 .br 副本、体积小于 .gz、反解一致。"""

    def setUp(self) -> None:
        self.sources = list(_iter_production_sources())
        self.assertGreater(
            len(self.sources),
            0,
            "production target dirs 必有至少一个符合预压缩条件的源文件",
        )

    def test_every_source_has_br_sibling(self) -> None:
        missing = [
            str(s.relative_to(REPO_ROOT))
            for s in self.sources
            if not s.with_suffix(s.suffix + ".br").is_file()
        ]
        self.assertEqual(
            missing,
            [],
            f"{len(missing)} production sources 缺 .br 副本: {missing[:5]}"
            "...; 跑 `uv run python scripts/precompress_static.py` 生成",
        )

    def test_every_br_smaller_or_equal_than_gz(self) -> None:
        """.br 体积应小于 .gz（允许 5% tolerance，见采样用例）。"""
        regressed = []
        for s in self.sources:
            gz = s.with_suffix(s.suffix + ".gz")
            br = s.with_suffix(s.suffix + ".br")
            if not (gz.is_file() and br.is_file()):
                continue
            gz_size = gz.stat().st_size
            br_size = br.stat().st_size
            # 5% tolerance, see docstring
            if br_size > gz_size * 1.05:
                regressed.append(
                    (
                        str(s.relative_to(REPO_ROOT)),
                        gz_size,
                        br_size,
                        round((br_size / gz_size - 1) * 100, 1),
                    )
                )
        self.assertEqual(
            regressed,
            [],
            "以下 .br 体积 > .gz × 1.05 (brotli 应严格优于 gzip 或被 "
            f"skipped_no_gain): {regressed[:3]}",
        )

    def test_br_decompress_byte_equal_to_source(self) -> None:
        """.br 反解必须 byte-equal 原 source (defends against stale)。

        采样 5 个，同 gzip 测试理由。
        """
        import brotli  # type: ignore[import-untyped]

        sampled = self.sources[:5]
        for s in sampled:
            br = s.with_suffix(s.suffix + ".br")
            if not br.is_file():
                continue
            with self.subTest(source=str(s.relative_to(REPO_ROOT))):
                raw_expected = s.read_bytes()
                raw_actual = brotli.decompress(br.read_bytes())
                self.assertEqual(
                    raw_expected,
                    raw_actual,
                    f".br stale: {s} 解压后 ≠ 原文件 — 跑 precompress 重新生成",
                )


# ---------------------------------------------------------------------------
# 3. Target dirs registration drift guard
# ---------------------------------------------------------------------------


class TestProductionTargetDirsRegistered(unittest.TestCase):
    """``DEFAULT_TARGET_DIRS`` 须含 css/js/locales/lottie 且路径存在。"""

    def test_default_target_dirs_contain_expected_subdirs(self) -> None:
        names = [d.name for d in DEFAULT_TARGET_DIRS]
        for expected in ("css", "js", "locales", "lottie"):
            self.assertIn(
                expected,
                names,
                f"DEFAULT_TARGET_DIRS 缺 {expected!r} 子目录；路径漂移?",
            )

    def test_all_target_dirs_exist_on_disk(self) -> None:
        missing = [
            str(d.relative_to(REPO_ROOT)) for d in DEFAULT_TARGET_DIRS if not d.is_dir()
        ]
        self.assertEqual(
            missing,
            [],
            f"DEFAULT_TARGET_DIRS 中有不存在的路径: {missing} — 路径漂移?",
        )


# ---------------------------------------------------------------------------
# 4. precompress --check 在 production assets 上 exit 0 (no stale)
# ---------------------------------------------------------------------------


class TestPrecompressCheckExitsCleanInProduction(unittest.TestCase):
    """``scripts/precompress_static.py --check`` 在 production assets 上必 exit 0。

    本测试与 ci_gate.py 已经跑过的 precompress --check 重复，但
    这里的价值是：pytest 本地跑 ``uv run pytest``（跳过 ci_gate）
    也能立刻发现 stale precompress，不必等 ci_gate run 才知道。
    """

    def test_precompress_check_no_stale(self) -> None:
        result = subprocess.run(
            [
                sys.executable,
                str(REPO_ROOT / "scripts" / "precompress_static.py"),
                "--check",
            ],
            cwd=REPO_ROOT,
            capture_output=True,
            text=True,
            timeout=120,
        )
        self.assertEqual(
            result.returncode,
            0,
            f"precompress_static.py --check exit code {result.returncode}; "
            f"stale precompress detected. stdout:\n{result.stdout}\n"
            f"stderr:\n{result.stderr}",
        )


if __name__ == "__main__":
    unittest.main()
