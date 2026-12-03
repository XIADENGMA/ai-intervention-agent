"""Brotli 预压缩与 ``br`` > ``gzip`` > identity 静态文件协商。

覆盖：

1. ``compress_file_br``：产出 ``.br``、跳过过小/已 fresh/无 brotli、原子写入、no_gain；
2. ``run()`` 双副本模式每个源最多 gzip + br 两条 Result；
3. ``static.py`` 按 ``Accept-Encoding`` 选 ``.br``、``.gz`` 或原文件，并设 ``Vary``。

After the cutover the Flask static route is gone. This file tests the pre-compress script, which stays. The HTTP negotiation is locked by the static scenarios.
"""

from __future__ import annotations

import os
import random
import re
import sys
from pathlib import Path
from unittest.mock import patch

import pytest

REPO_ROOT = Path(__file__).resolve().parent.parent

from scripts import precompress_static

# brotli 不可用时，需要它的用例会被跳过。
BROTLI_AVAILABLE = precompress_static.BROTLI_AVAILABLE


# ===========================================================================
# A. compress_file_br 单元行为
# ===========================================================================


@pytest.mark.skipif(not BROTLI_AVAILABLE, reason="brotli not importable")
class TestCompressFileBrUnit:
    """:func:`scripts.precompress_static.compress_file_br` 的单元行为。"""

    def test_compresses_large_text_file(self, tmp_path: Path) -> None:
        """正常 case：大于 MIN_SIZE_BYTES 的文本文件成功压成 .br。"""
        source = tmp_path / "big.css"
        source.write_text("body { color: red; }\n" * 100, encoding="utf-8")
        result = precompress_static.compress_file_br(source)

        assert result.action == "compressed"
        assert result.encoding == "br"
        assert result.original_size == source.stat().st_size
        assert result.compressed_size > 0
        assert result.compressed_size < result.original_size, "Brotli 应该比原文件小"

        br_path = tmp_path / "big.css.br"
        assert br_path.is_file(), ".br 文件应该被原子写入"
        assert br_path.stat().st_size == result.compressed_size

    def test_skipped_small(self, tmp_path: Path) -> None:
        """小于 MIN_SIZE_BYTES 的文件不应被压缩。"""
        source = tmp_path / "tiny.css"
        source.write_text("p{}", encoding="utf-8")
        assert source.stat().st_size < precompress_static.MIN_SIZE_BYTES

        result = precompress_static.compress_file_br(source)
        assert result.action == "skipped_small"
        assert not (tmp_path / "tiny.css.br").exists()

    def test_skipped_ext_for_already_compressed(self, tmp_path: Path) -> None:
        """已经是 ``.br`` 后缀的文件不能再被压缩（防止递归压）。"""
        source = tmp_path / "already.br"
        source.write_bytes(b"x" * 1000)

        result = precompress_static.compress_file_br(source)
        assert result.action == "skipped_ext"

    def test_skipped_fresh_when_br_newer(self, tmp_path: Path) -> None:
        """``.br`` 已存在且 mtime ≥ 源 → skipped_fresh。"""
        source = tmp_path / "stable.js"
        source.write_text(
            "var x = " + ("1234567890," * 100) + "0;\n" * 5, encoding="utf-8"
        )
        # ── 确认源文件 >= MIN_SIZE_BYTES，否则 compress_file_br 直接 skipped_small
        assert source.stat().st_size >= precompress_static.MIN_SIZE_BYTES

        first = precompress_static.compress_file_br(source)
        assert first.action == "compressed", f"setup 期望第一次压缩成功：{first.action}"

        # 第二次跑应该是 skipped_fresh（br 已经 fresh 了）
        result = precompress_static.compress_file_br(source)
        assert result.action == "skipped_fresh"
        assert result.encoding == "br"
        assert result.original_size > 0

    def test_recompresses_when_br_mtime_fresh_but_content_stale(
        self, tmp_path: Path
    ) -> None:
        """``.br`` mtime 看似 fresh 但内容旧时必须重压。"""
        source = tmp_path / "stable.js"
        source.write_text("new-content\n" * 1000, encoding="utf-8")
        br = source.with_suffix(".js.br")
        assert precompress_static._brotli_mod is not None
        br.write_bytes(precompress_static._brotli_mod.compress(b"old-content\n" * 1000))

        future = source.stat().st_mtime + 100
        os.utime(br, (future, future))

        result = precompress_static.compress_file_br(source)
        assert result.action == "compressed"
        assert precompress_static._brotli_mod.decompress(br.read_bytes()) == (
            source.read_bytes()
        )

    def test_skipped_no_gain_for_random_bytes(self, tmp_path: Path) -> None:
        """随机字节流（高 entropy）压缩后不比原文件小 → skipped_no_gain，不留 .br。"""
        source = tmp_path / "random.json"
        # 固定种子的随机字节：每次运行相同，brotli 压不动
        source.write_bytes(random.Random(0).randbytes(800))

        result = precompress_static.compress_file_br(source)

        assert result.action == "skipped_no_gain"
        assert not (tmp_path / "random.json.br").exists()

    def test_atomic_write_leaves_no_temporary_file(self, tmp_path: Path) -> None:
        """原子写入完成后，目录里不留 ``.tmp.precompress.*`` 临时文件。"""
        # 临时文件名随即被 rename，看不到；改为黑盒检查：
        # 跑完后只能看到 .br，没有 .tmp.precompress.* 残留
        source = tmp_path / "stable.css"
        source.write_text("body { } " * 200, encoding="utf-8")
        precompress_static.compress_file_br(source)

        residuals = list(tmp_path.glob(".tmp.precompress.*"))
        assert not residuals, f"原子写入后不该有临时文件残留，找到：{residuals}"

    @pytest.mark.skipif(sys.platform == "win32", reason="POSIX permission bits")
    def test_compressed_copies_are_readable_like_their_source(
        self, tmp_path: Path
    ) -> None:
        """``mkstemp`` 建出的临时文件是 0600，``os.replace`` 之后副本若保持这个权限，
        与 0644 的源文件并排，就只有构建者本人能读（本地构建的 sdist / wheel 与
        共享环境里别的用户）。副本必须和源文件一样是 0644。"""
        source = tmp_path / "stable.css"
        source.write_text("body { } " * 200, encoding="utf-8")
        source.chmod(0o644)

        precompress_static.compress_file(source)
        precompress_static.compress_file_br(source)

        for suffix in (".gz", ".br"):
            mode = (tmp_path / f"stable.css{suffix}").stat().st_mode & 0o777
            assert mode == 0o644, (suffix, oct(mode))

    def test_compressed_smaller_than_gzip_for_typical_assets(
        self, tmp_path: Path
    ) -> None:
        """同一段大文本 brotli 体积应不大于 gzip。"""
        text = "\n".join(
            [
                f".class-{i} {{ color: #{i % 0xFFFFFF:06x}; padding: {i}px; }}"
                for i in range(500)
            ]
        )
        source = tmp_path / "large.css"
        source.write_text(text, encoding="utf-8")
        precompress_static.compress_file(source)
        precompress_static.compress_file_br(source)

        gz_size = (tmp_path / "large.css.gz").stat().st_size
        br_size = (tmp_path / "large.css.br").stat().st_size

        assert br_size <= gz_size, (
            f"设计假设 brotli ≤ gzip; 实测 br={br_size} gz={gz_size}"
        )


class TestCompressFileBrGracefulDegradation:
    """``BROTLI_AVAILABLE=False`` 时 compress_file_br 返回 skipped_no_brotli，不报错。"""

    def test_returns_skipped_no_brotli(self, tmp_path: Path) -> None:
        source = tmp_path / "big.css"
        source.write_text("body { color: red; }\n" * 100, encoding="utf-8")

        with patch.object(precompress_static, "BROTLI_AVAILABLE", False):
            result = precompress_static.compress_file_br(source)
        assert result.action == "skipped_no_brotli"
        assert not (tmp_path / "big.css.br").exists()


# ===========================================================================
# B. run() 双副本模式
# ===========================================================================


@pytest.mark.skipif(not BROTLI_AVAILABLE, reason="brotli not importable")
class TestRunDualMode:
    """``run()`` 在 enable_brotli=True 时每个源产出 (gz, br) 两条 Result。"""

    def test_run_emits_both_encodings(self, tmp_path: Path) -> None:
        d = tmp_path / "static"
        d.mkdir()
        for name in ("a.css", "b.js"):
            (d / name).write_text(("x" * 800), encoding="utf-8")

        out = precompress_static.run(directories=[d], enable_brotli=True)
        results = out["results"]

        # 每个源 2 条 Result（gzip + br）
        sources = sorted({r.source for r in results})
        assert len(sources) == 2, f"应该处理 2 个源文件，实际 {sources}"

        encodings_per_source = {
            s: sorted({r.encoding for r in results if r.source == s}) for s in sources
        }
        for s, encs in encodings_per_source.items():
            assert encs == ["br", "gzip"], (
                f"{s} 应该既有 gzip 又有 br Result，实际 {encs}"
            )

    def test_run_no_brotli_flag_falls_back(self, tmp_path: Path) -> None:
        """``enable_brotli=False`` 时仅产出 gzip Result。"""
        d = tmp_path / "static"
        d.mkdir()
        (d / "x.css").write_text(("y" * 800), encoding="utf-8")

        out = precompress_static.run(directories=[d], enable_brotli=False)
        encodings = {r.encoding for r in out["results"]}
        assert encodings == {"gzip"}, f"--no-brotli 应该只产 gzip，实际 {encodings}"

    def test_run_brotli_unavailable_auto_fallback(self, tmp_path: Path) -> None:
        """``BROTLI_AVAILABLE=False`` → run() 自动降级仅 gzip。"""
        d = tmp_path / "static"
        d.mkdir()
        (d / "y.css").write_text(("z" * 800), encoding="utf-8")

        with patch.object(precompress_static, "BROTLI_AVAILABLE", False):
            out = precompress_static.run(directories=[d], enable_brotli=True)
        encodings = {r.encoding for r in out["results"]}
        assert encodings == {"gzip"}, (
            f"BROTLI_AVAILABLE=False 应自动 fallback 仅 gzip，实际 {encodings}"
        )

    def test_clean_removes_both_gz_and_br(self, tmp_path: Path) -> None:
        d = tmp_path / "static"
        d.mkdir()
        # 手工放置两种产物文件
        (d / "f.css.gz").write_bytes(b"\x1f\x8b" + b"x" * 50)
        (d / "f.css.br").write_bytes(b"\xce\xb2" + b"x" * 50)

        out = precompress_static.run(directories=[d], clean=True)
        cleaned = [r for r in out["results"] if r.action == "cleaned"]
        encodings = sorted({r.encoding for r in cleaned})
        assert encodings == ["br", "gzip"], (
            f"--clean 应该同时清 gzip 和 br，实际 cleaned encodings={encodings}"
        )
        assert not (d / "f.css.gz").exists()
        assert not (d / "f.css.br").exists()

    def test_check_mode_detects_stale_for_br(self, tmp_path: Path) -> None:
        """check 模式：源已有 .gz 但没有 .br → ``needs_compress`` for br。"""
        d = tmp_path / "static"
        d.mkdir()
        source = d / "stale.css"
        source.write_text("a" * 800, encoding="utf-8")

        # 只生成 .gz，模拟仅有 gzip 预压缩产物
        precompress_static.compress_file(source)

        out = precompress_static.run(directories=[d], check=True)
        actions_per_encoding = {
            r.encoding: r.action for r in out["results"] if r.source == source
        }
        assert actions_per_encoding.get("gzip") == "skipped_fresh"
        assert actions_per_encoding.get("br") == "needs_compress", (
            "check 模式应该报告 br 缺失"
        )


# ===========================================================================
# F. precompress_static.py source-text invariants
# ===========================================================================


class TestPrecompressSourceInvariants:
    def setup_method(self) -> None:
        self.text = (REPO_ROOT / "scripts" / "precompress_static.py").read_text(
            encoding="utf-8"
        )

    def test_brotli_constant_defined(self) -> None:
        assert re.search(r"BROTLI_QUALITY\s*=\s*\d+", self.text), (
            "期望模块顶部声明 ``BROTLI_QUALITY = N``"
        )

    def test_brotli_available_flag(self) -> None:
        assert "BROTLI_AVAILABLE" in self.text, (
            "graceful degradation 需要 ``BROTLI_AVAILABLE`` 标志"
        )

    def test_compress_file_br_function(self) -> None:
        assert re.search(r"def\s+compress_file_br\s*\(", self.text), (
            "期望定义 ``compress_file_br()`` 函数"
        )

    def test_brotli_quality_max(self) -> None:
        """BROTLI_QUALITY 应是 11（最高）：预压缩只在构建时运行一次，追求最小体积。"""
        m = re.search(r"BROTLI_QUALITY\s*=\s*(\d+)", self.text)
        assert m is not None
        assert int(m.group(1)) == 11, f"期望 BROTLI_QUALITY=11 (max)，实际 {m.group(1)}"

    def test_skip_extensions_includes_br(self) -> None:
        assert '".br"' in self.text, "SKIP_EXTENSIONS 必须包含 .br 否则会递归压 .br.br"
