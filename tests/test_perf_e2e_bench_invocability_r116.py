"""``scripts/perf_e2e_bench.py --quick``：五条 benchmark 可调用且 ``samples_ms`` 非空。

AST 校验 subprocess/import 使用 ``ai_intervention_agent.web_ui``，禁止 ``web_ui.py`` 与裸 ``import web_ui``（``run_all`` 会吞异常）。
"""

from __future__ import annotations

import ast
import json
import os
import subprocess
import sys
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
PERF_BENCH_PATH = REPO_ROOT / "scripts" / "perf_e2e_bench.py"
EXPECTED_BENCHMARKS = (
    "import_web_ui",
    "web_ui_construct",
    "web_ui_route_setup",
    "socket_listen_after_construct",
    "spawn_to_listen",
    "html_render",
    "api_health_round_trip",
    "api_config_round_trip",
)
BASELINE_BENCHMARKS = (
    "import_web_ui",
    "spawn_to_listen",
    "html_render",
    "api_health_round_trip",
    "api_config_round_trip",
)


def _collect_subprocess_argv_string_literals(source: str) -> list[str]:
    """提取 ``subprocess.{run,Popen}(...)`` argv 列表中的字符串字面量。

    只统计 AST 中的字面量，不误命中注释里的历史路径。
    """
    tree = ast.parse(source)
    found: list[str] = []
    for node in ast.walk(tree):
        if not isinstance(node, ast.Call):
            continue
        # 必须形如 ``subprocess.X(...)``
        func = node.func
        if not (
            isinstance(func, ast.Attribute)
            and isinstance(func.value, ast.Name)
            and func.value.id == "subprocess"
            and func.attr in {"run", "Popen", "call", "check_call", "check_output"}
        ):
            continue
        if not node.args:
            continue
        first = node.args[0]
        if not isinstance(first, ast.List):
            continue
        for elt in first.elts:
            if isinstance(elt, ast.Constant) and isinstance(elt.value, str):
                found.append(elt.value)
    return found


def _collect_subprocess_run_dash_c_payloads(source: str) -> list[str]:
    """提取 ``subprocess.run([..., "-c", "..."], ...)`` 的 ``-c`` 后字符串。

    专门给 ``bench_import_web_ui`` 那种把 Python 表达式拼成 ``-c`` payload
    的场景；payload 里 import 哪个模块决定在 src/ 布局下是否会静默失败。
    可能由 string concatenation 拼成（CPython AST 把 ``"a " "b"`` 折叠为
    单个 Constant，但 ``"a " + "b"`` 不会折叠），本函数只看连续 string
    literals 与单 Constant，足够覆盖项目实际写法。
    """
    tree = ast.parse(source)
    payloads: list[str] = []
    for node in ast.walk(tree):
        if not isinstance(node, ast.Call):
            continue
        func = node.func
        if not (
            isinstance(func, ast.Attribute)
            and isinstance(func.value, ast.Name)
            and func.value.id == "subprocess"
            and func.attr in {"run", "Popen", "call", "check_call", "check_output"}
        ):
            continue
        if not node.args or not isinstance(node.args[0], ast.List):
            continue
        elts = node.args[0].elts
        # 找 "-c" 元素位置
        for i, elt in enumerate(elts):
            if (
                isinstance(elt, ast.Constant)
                and elt.value == "-c"
                and i + 1 < len(elts)
            ):
                next_elt = elts[i + 1]
                if isinstance(next_elt, ast.Constant) and isinstance(
                    next_elt.value, str
                ):
                    payloads.append(next_elt.value)
                # 处理形如 ``"a " "b"`` Python 隐式 concat 已被 AST 合并为
                # 单 Constant；不处理 ``a + b`` 表达式（项目当前没用）。
    return payloads


class TestPerfBenchSourceContainsR116Fix(unittest.TestCase):
    """AST 扫描 ``perf_e2e_bench.py`` 的 subprocess argv。

    不把注释里的历史路径误报为回归。
    """

    def setUp(self) -> None:
        self.assertTrue(
            PERF_BENCH_PATH.exists(),
            f"{PERF_BENCH_PATH} 必须存在",
        )
        self.src = PERF_BENCH_PATH.read_text(encoding="utf-8")

    def test_import_web_ui_dash_c_payload_uses_qualified_module(self) -> None:
        """``-c`` payload 必须用 ``from ai_intervention_agent import web_ui``，禁止裸 ``import web_ui``。

        裸名在 src/ 布局下会 ModuleNotFoundError，且 ``run_all`` 会吞掉异常。
        """
        payloads = _collect_subprocess_run_dash_c_payloads(self.src)
        self.assertGreater(
            len(payloads), 0, "没找到任何 subprocess `-c` payload，AST 扫描可能漂移"
        )
        for payload in payloads:
            with self.subTest(payload=payload[:60]):
                # 必须出现新写法
                self.assertIn(
                    "from ai_intervention_agent import web_ui",
                    payload,
                    "subprocess `-c` payload 必须用完整包路径 import",
                )
                # 不允许残留旧写法（在 -c 字符串里 import web_ui 就是裸名）
                # 用单词边界判断避免命中 ``ai_intervention_agent.web_ui``
                # 的子串
                lines = payload.split(";")
                for line in lines:
                    stripped = line.strip()
                    self.assertFalse(
                        stripped.startswith("import web_ui")
                        and not stripped.startswith("import web_ui_"),
                        f"`-c` payload 仍含裸 `import web_ui`（应改用包路径）: "
                        f"{stripped!r}",
                    )

    def test_subprocess_argv_uses_dash_m_module_invocation(self) -> None:
        """subprocess argv 不得含 ``web_ui.py``，须有 ``-m`` 与 ``ai_intervention_agent.web_ui``。

        从仓库根目录直接运行 ``web_ui.py`` 会立即 exit 2。
        """
        argv_strings = _collect_subprocess_argv_string_literals(self.src)
        self.assertGreater(
            len(argv_strings),
            0,
            "没找到任何 subprocess argv 字面量，AST 扫描可能漂移",
        )
        # 反向：旧写法不能存在于任何 subprocess argv
        self.assertNotIn(
            "web_ui.py",
            argv_strings,
            f"subprocess argv 仍含 `web_ui.py`（应改用 `python -m`）: argv={argv_strings}",
        )
        # 正向：新写法的两个元素必须都存在
        self.assertIn(
            "-m",
            argv_strings,
            "subprocess argv 应该有 `-m` 元素",
        )
        self.assertIn(
            "ai_intervention_agent.web_ui",
            argv_strings,
            "subprocess argv 应该有 `ai_intervention_agent.web_ui` 元素",
        )

    def test_r116_invocable_entry_present(self) -> None:
        """``perf_e2e_bench.py`` 保持 ``__main__`` 可调用入口。"""
        self.assertIn(
            'if __name__ == "__main__":',
            self.src,
            "perf_e2e_bench.py 必须保持可直接调用",
        )


class TestPerfBenchAllBenchmarksActuallyRun(unittest.TestCase):
    """真跑一次 ``perf_e2e_bench.py --quick``，验证全部 benchmark
    都能产出非空 ``samples_ms``。

    防止 ``run_all`` 的 ``try/except Exception`` 把 RuntimeError 吞成
    ``error`` 字段而不失败。
    """

    @classmethod
    def setUpClass(cls) -> None:
        # 不能在 import 期跑，否则会拖测试导入到 ~10 s。
        # ``--quick`` 把 iterations 砍到最少（import_web_ui=2、spawn=2、
        # html_render=30、api_*=5），整段 wall < 30 s。
        env = {
            **os.environ,
            "AI_INTERVENTION_AGENT_NO_BROWSER": "1",
        }
        # ``capture_output=True`` 让 stdout/stderr 不污染 pytest output。
        # ``check=False`` 让 non-zero exit 不抛异常，便于读 stdout 里的
        # JSON 内容判定具体哪条 bench fail。
        result = subprocess.run(
            [
                sys.executable,
                str(PERF_BENCH_PATH),
                "--quick",
            ],
            cwd=REPO_ROOT,
            capture_output=True,
            text=True,
            timeout=120,
            env=env,
            check=False,
        )
        cls._result = result
        # ``perf_e2e_bench.py`` 把 JSON dump 到 stdout。
        try:
            cls._payload = json.loads(result.stdout)
        except json.JSONDecodeError as e:
            cls._payload = {}
            cls._json_error = (
                f"perf_e2e_bench.py stdout 不是合法 JSON: {e}; "
                f"stdout[:500]={result.stdout[:500]!r}; "
                f"stderr[:500]={result.stderr[:500]!r}"
            )
        else:
            cls._json_error = None

    def test_subprocess_exited_zero(self) -> None:
        """``perf_e2e_bench.py --quick`` 整体 exit code 必须 0。"""
        self.assertIsNone(
            self._json_error,
            f"修复后 ``--quick`` 模式必须能跑通: {self._json_error}",
        )
        self.assertEqual(
            self._result.returncode,
            0,
            f"perf_e2e_bench.py --quick rc={self._result.returncode}; "
            f"stderr={self._result.stderr[:1000]}",
        )

    def test_all_benchmarks_present_in_payload(self) -> None:
        """所有 benchmark 名都要在 payload top-level（结构锁）。"""
        self.assertIsNone(self._json_error, self._json_error)
        for name in EXPECTED_BENCHMARKS:
            self.assertIn(
                name,
                self._payload,
                f"benchmark {name!r} 缺失，可能被新一轮 refactor 漏掉",
            )

    def test_all_benchmarks_have_samples(self) -> None:
        """每条 benchmark 的 ``samples_ms`` 非空且 ``iterations > 0``。

        空样本表示 benchmark 被静默跳过。
        """
        self.assertIsNone(self._json_error, self._json_error)
        for name in EXPECTED_BENCHMARKS:
            with self.subTest(benchmark=name):
                bench = self._payload[name]
                self.assertNotIn(
                    "error",
                    bench,
                    f"{name} 报错: {bench.get('error', '')}; benchmark 未成功运行",
                )
                samples = bench.get("samples_ms", [])
                self.assertGreater(
                    len(samples),
                    0,
                    f"{name} samples_ms 为空 —— benchmark 没真跑",
                )
                self.assertGreater(
                    bench.get("iterations", 0),
                    0,
                    f"{name} iterations=0 —— benchmark 没真跑",
                )
                self.assertGreaterEqual(
                    float(bench.get("median_ms", -1.0)),
                    0.0,
                    f"{name} median_ms 非数字或负数: {bench.get('median_ms')!r}",
                )


class TestPerfGateAlsoSeesRefreshedBaseline(unittest.TestCase):
    """``tests/data/perf_e2e_baseline.json`` 结构有效且含 release-gate 五条 benchmark。"""

    def test_baseline_json_loads_and_has_release_gate_benchmarks(self) -> None:
        baseline_path = REPO_ROOT / "tests" / "data" / "perf_e2e_baseline.json"
        self.assertTrue(
            baseline_path.exists(),
            f"perf baseline {baseline_path} 必须存在",
        )
        payload = json.loads(baseline_path.read_text(encoding="utf-8"))
        self.assertIn(
            "benchmarks",
            payload,
            "baseline JSON top-level 必须有 ``benchmarks`` 字段（perf_gate 期望）",
        )
        bench = payload["benchmarks"]
        for name in BASELINE_BENCHMARKS:
            with self.subTest(benchmark=name):
                self.assertIn(
                    name,
                    bench,
                    f"baseline 缺 benchmark {name!r}",
                )
                self.assertIn("median_ms", bench[name])
                self.assertGreater(
                    float(bench[name]["median_ms"]),
                    0.0,
                    f"baseline {name} median_ms <= 0",
                )


if __name__ == "__main__":
    unittest.main()
