"""静态资源 gzip 预压缩与 ``_send_with_optional_gzip`` 协商。

``precompress_static.py`` 为大文件写 ``.gz``；路由在客户端接受 gzip 且 sibling 存在时发预压缩体并打 ``Vary: Accept-Encoding``。

The Rust cutover removed the Python code that this file tested. Only the checks of `scripts/precompress_static.py` and the compressed assets stay. The record is docs/rust-rewrite/cutover/tests-done-b.tsv.
"""

from __future__ import annotations

import gzip
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

import scripts.precompress_static as precompress

REPO_ROOT = Path(__file__).resolve().parent.parent


class TestShouldCompress(unittest.TestCase):
    """``_should_compress`` 的边界条件：跳过小文件、跳过已压缩扩展名。"""

    def test_skips_small_files(self) -> None:
        with TemporaryDirectory() as tmp:
            p = Path(tmp) / "tiny.js"
            p.write_bytes(b"x" * 100)
            should, reason = precompress._should_compress(p)
            self.assertFalse(should)
            self.assertEqual(reason, "skipped_small")

    def test_skips_already_compressed_extensions(self) -> None:
        with TemporaryDirectory() as tmp:
            for ext in [".gz", ".png", ".woff2", ".jpg", ".webp"]:
                p = Path(tmp) / f"big{ext}"
                p.write_bytes(b"x" * 10000)
                should, reason = precompress._should_compress(p)
                self.assertFalse(should, f"{ext} 应该被跳过")
                self.assertEqual(reason, "skipped_ext")

    def test_compresses_eligible_text_files(self) -> None:
        with TemporaryDirectory() as tmp:
            p = Path(tmp) / "main.js"
            p.write_bytes(b"function noop() {}\n" * 1000)
            should, reason = precompress._should_compress(p)
            self.assertTrue(should)
            self.assertEqual(reason, "compressed")


class TestCompressFile(unittest.TestCase):
    """``compress_file``：写盘原子性、idempotent、no-gain 反检。"""

    def test_creates_gz_sibling(self) -> None:
        with TemporaryDirectory() as tmp:
            p = Path(tmp) / "main.js"
            p.write_bytes(b"console.log('hello');\n" * 500)
            r = precompress.compress_file(p)
            self.assertEqual(r.action, "compressed")
            self.assertTrue(p.with_suffix(".js.gz").exists())
            self.assertGreater(r.original_size, r.compressed_size)
            self.assertGreater(r.saved_pct, 0)

    def test_gz_content_round_trips(self) -> None:
        with TemporaryDirectory() as tmp:
            p = Path(tmp) / "data.json"
            payload = b'{"hello": "world"}\n' * 1000
            p.write_bytes(payload)
            precompress.compress_file(p)
            gz = p.with_suffix(".json.gz")
            decompressed = gzip.decompress(gz.read_bytes())
            self.assertEqual(decompressed, payload, "gzip round-trip 必须 byte-perfect")

    def test_idempotent_with_mtime_zero(self) -> None:
        # ``compress_file`` 用 ``gzip.compress(..., mtime=0)``，重复跑应得到
        # byte-identical 输出；这个 invariant 让 CI ``--check`` 可靠。
        with TemporaryDirectory() as tmp:
            p = Path(tmp) / "main.js"
            p.write_bytes(b"x" * 10000)
            precompress.compress_file(p)
            first = p.with_suffix(".js.gz").read_bytes()
            # 强制重新压缩（删 .gz 让 _is_fresh 判 stale）
            p.with_suffix(".js.gz").unlink()
            precompress.compress_file(p)
            second = p.with_suffix(".js.gz").read_bytes()
            self.assertEqual(first, second, "mtime=0 让两次压缩输出 byte-identical")

    def test_skips_when_gz_already_fresh(self) -> None:
        with TemporaryDirectory() as tmp:
            p = Path(tmp) / "main.js"
            p.write_bytes(b"x" * 10000)
            r1 = precompress.compress_file(p)
            self.assertEqual(r1.action, "compressed")
            r2 = precompress.compress_file(p)
            self.assertEqual(
                r2.action,
                "skipped_fresh",
                "已新鲜的 .gz 不应被重压（避免 CI mtime 漂移）",
            )

    def test_recompresses_when_gz_mtime_fresh_but_content_stale(self) -> None:
        with TemporaryDirectory() as tmp:
            p = Path(tmp) / "main.js"
            p.write_bytes(b"new-content\n" * 1000)
            gz = p.with_suffix(".js.gz")
            gz.write_bytes(gzip.compress(b"old-content\n" * 1000, mtime=0))

            # 模拟 git checkout / 缓存恢复后：副本 mtime 看起来更新，但内容来自旧源。
            future = p.stat().st_mtime + 100
            import os

            os.utime(gz, (future, future))

            r = precompress.compress_file(p)
            self.assertEqual(r.action, "compressed")
            self.assertEqual(gzip.decompress(gz.read_bytes()), p.read_bytes())

    def test_recompresses_when_source_newer(self) -> None:
        import os
        import time

        with TemporaryDirectory() as tmp:
            p = Path(tmp) / "main.js"
            p.write_bytes(b"x" * 10000)
            precompress.compress_file(p)
            gz = p.with_suffix(".js.gz")
            # 把 .gz 的 mtime 拨到过去，模拟「源文件已更新」
            old = gz.stat().st_mtime - 100
            os.utime(gz, (old, old))
            time.sleep(0.01)
            p.write_bytes(b"y" * 10000)
            r = precompress.compress_file(p)
            self.assertEqual(r.action, "compressed", "源比 .gz 新时必须重压")

    def test_skips_when_no_gain(self) -> None:
        # 边界：随机字节（已经 high-entropy）gzip 后通常比原文件大。
        # 此时不应留下一个比原文件还大的 .gz 副本。
        with TemporaryDirectory() as tmp:
            p = Path(tmp) / "random.bin.css"  # .css 让 _should_compress 通过
            # 用 ``os.urandom`` 模拟：gzip 通常会膨胀 ~0.03%
            import os

            p.write_bytes(os.urandom(8192))
            r = precompress.compress_file(p)
            # 要么 skipped_no_gain，要么 compressed（urandom 偶尔运气好压得动）
            self.assertIn(r.action, ("skipped_no_gain", "compressed"))
            if r.action == "skipped_no_gain":
                self.assertFalse(
                    p.with_suffix(".css.gz").exists(),
                    "no_gain 路径必须不写 .gz 文件，不能误导 serve_* 协商",
                )


class TestCleanDir(unittest.TestCase):
    """``--clean`` 模式：删除 .gz，保留源文件。"""

    def test_clean_removes_only_gz(self) -> None:
        with TemporaryDirectory() as tmp:
            d = Path(tmp)
            (d / "main.js").write_bytes(b"// js")
            (d / "main.js.gz").write_bytes(b"\x1f\x8b\x08\x00")  # gzip magic
            (d / "main.css").write_bytes(b"/* css */")
            (d / "data.json.gz").write_bytes(b"\x1f\x8b\x08\x00")

            results = precompress.clean_dir(d)
            self.assertEqual(len(results), 2)
            self.assertTrue(all(r.action == "cleaned" for r in results))
            # 源文件仍在
            self.assertTrue((d / "main.js").exists())
            self.assertTrue((d / "main.css").exists())
            # .gz 都没了
            self.assertFalse((d / "main.js.gz").exists())
            self.assertFalse((d / "data.json.gz").exists())

    def test_clean_on_missing_dir_is_safe(self) -> None:
        # 防御性：目录不存在时 clean 应返回空列表，不 raise
        results = precompress.clean_dir(Path("/non/existent/path"))
        self.assertEqual(results, [])


class TestRunIntegration(unittest.TestCase):
    """``run()`` 端到端：扫多个目录、汇总 results。"""

    def test_run_scans_multiple_directories(self) -> None:
        with TemporaryDirectory() as tmp:
            base = Path(tmp)
            css = base / "css"
            js = base / "js"
            css.mkdir()
            js.mkdir()
            (css / "main.css").write_bytes(b"body { color: red; }" * 1000)
            (js / "app.js").write_bytes(b"console.log('hi');" * 1000)
            # 一个不该被压的
            (js / "small.js").write_bytes(b"// tiny")

            out = precompress.run(directories=[css, js], verbose=False)
            actions = [r.action for r in out["results"]]
            self.assertIn("compressed", actions)
            self.assertIn("skipped_small", actions)
            self.assertTrue((css / "main.css.gz").exists())
            self.assertTrue((js / "app.js.gz").exists())
            self.assertFalse((js / "small.js.gz").exists())

    def test_run_check_mode_does_not_write(self) -> None:
        with TemporaryDirectory() as tmp:
            d = Path(tmp)
            (d / "main.js").write_bytes(b"x" * 10000)
            out = precompress.run(directories=[d], check=True)
            actions = [r.action for r in out["results"]]
            self.assertIn(
                "needs_compress",
                actions,
                "check 模式必须报告 needs_compress 而不是真的写 .gz",
            )
            self.assertFalse((d / "main.js.gz").exists(), "check 模式不应写盘")

    def test_main_check_returns_1_when_stale(self) -> None:
        with TemporaryDirectory() as tmp:
            d = Path(tmp)
            (d / "main.js").write_bytes(b"x" * 10000)
            rc = precompress._main(["--check", "--dir", str(d)])
            self.assertEqual(rc, 1, "check 模式发现 stale 时必须 exit 1（CI gate 用）")

    def test_main_check_returns_0_when_all_fresh(self) -> None:
        # ``--check`` 需 gzip 与 br 副本齐备；本用例只验证 fresh 时 _main 返回 0。
        with TemporaryDirectory() as tmp:
            d = Path(tmp)
            (d / "main.js").write_bytes(b"x" * 10000)
            precompress.compress_file(d / "main.js")
            if precompress.BROTLI_AVAILABLE:
                precompress.compress_file_br(d / "main.js")
            rc = precompress._main(["--check", "--dir", str(d)])
            self.assertEqual(rc, 0)


class TestSourceInvariants(unittest.TestCase):
    """源码不变量：避免后续重构悄悄打回这层优化。"""

    STATIC_PATH = (
        REPO_ROOT / "src" / "ai_intervention_agent" / "web_ui_routes" / "static.py"
    )
    PRECOMP_PATH = REPO_ROOT / "scripts" / "precompress_static.py"

    def test_precompress_uses_mtime_zero(self) -> None:
        # idempotent / reproducible build 依赖 mtime=0
        src = self.PRECOMP_PATH.read_text(encoding="utf-8")
        self.assertIn(
            "mtime=0",
            src,
            "precompress 必须用 mtime=0 让两次跑产出 byte-identical 输出",
        )

    def test_precompress_min_size_threshold_documented(self) -> None:
        src = self.PRECOMP_PATH.read_text(encoding="utf-8")
        self.assertIn(
            "MIN_SIZE_BYTES",
            src,
            "MIN_SIZE_BYTES 阈值必须显式配置，让 reviewer 一眼看到「为什么有些文件没被压」",
        )

    def test_precompress_skip_extensions_includes_gz(self) -> None:
        # 防御：SKIP_EXTENSIONS 必须包含 .gz，否则会出现 .gz.gz 嵌套
        src = self.PRECOMP_PATH.read_text(encoding="utf-8")
        self.assertIn('".gz"', src, "SKIP_EXTENSIONS 必须包含 .gz 防嵌套")

    def test_tools_job_checks_precompress_after_minify_before_pytest(self) -> None:
        """tools 作业须先查 .min，再查 .gz/.br，最后才跑 pytest。

        ``--check`` 不写文件：.min 或 .gz/.br 过期时作业在 pytest 之前失败，
        不会让 pytest 读到 stale 的压缩产物。
        """
        import yaml

        workflow = REPO_ROOT / ".github" / "workflows" / "test.yml"
        doc = yaml.safe_load(workflow.read_text(encoding="utf-8"))
        commands = [
            line.strip()
            for step in doc["jobs"]["tools"]["steps"]
            for line in str(step.get("run", "")).splitlines()
        ]

        def position(command: str) -> int:
            self.assertIn(command, commands, f"tools 作业必须运行 {command}")
            return commands.index(command)

        minify_idx = position("uv run python scripts/minify_assets.py --check")
        precompress_idx = position(
            "uv run python scripts/precompress_static.py --check"
        )
        pytest_idx = next(i for i, c in enumerate(commands) if " pytest " in f" {c} ")
        self.assertLess(minify_idx, precompress_idx)
        self.assertLess(precompress_idx, pytest_idx)


class TestRepoBaselineGzPresence(unittest.TestCase):
    """smoke：repo 里至少一个 ``static/js/*.js.gz`` 实际存在。

    这条测试是「precompress_static.py 必须在 repo 落地后真的被运行过一次」
    的兜底；如果 .gz 文件被 .gitignore 排除掉了，本测试会立刻报错。
    """

    def test_at_least_one_gz_in_static_js(self) -> None:
        gz_files = list(
            (REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "js").glob(
                "*.js.gz"
            )
        )
        self.assertGreater(
            len(gz_files),
            0,
            "static/js/ 必须至少有一个 .js.gz；"
            "若是新 clone 的 repo，跑 ``uv run python scripts/precompress_static.py`` 生成；"
            "若是 .gitignore 把它们删了，需要把规则改成允许 .gz",
        )

    def test_largest_gz_is_smaller_than_source(self) -> None:
        # 找 static/js/ 下最大的 .gz，断言它的大小确实小于源
        gz_files = list(
            (REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "js").glob(
                "*.js.gz"
            )
        )
        if not gz_files:
            self.skipTest("没 .gz 可校验")
        for gz in gz_files:
            source = gz.with_suffix("")  # foo.js.gz → foo.js
            if not source.exists():
                continue
            self.assertLess(
                gz.stat().st_size,
                source.stat().st_size,
                f"{gz.name} 比源文件大 —— 该 .gz 应该被删掉，"
                "compress_file 的 no_gain 反检逻辑可能没有正确生效",
            )


if __name__ == "__main__":
    unittest.main()
