#!/usr/bin/env python3
"""本地与 CI 共用的 Python 侧门禁入口（uv / ruff / ty / i18n / pytest / minify 等）。

默认会改文件：``ruff format`` 修格式，压缩和预压缩重新生成资源。``--ci`` 只检查，
不改文件。``--with-vscode`` 会跑 npm 门禁并可能生成 ``.vsix``（结束时清理）。
"""

from __future__ import annotations

import argparse
import os
import shutil
import subprocess
import sys
from pathlib import Path


def _repo_root() -> Path:
    return Path(__file__).resolve().parents[1]


def _has_cmd(name: str) -> bool:
    return shutil.which(name) is not None


def _run(
    cmd: list[str],
    *,
    label: str | None = None,
    env: dict[str, str] | None = None,
) -> None:
    """运行命令；退出码不是 0 就立刻抛出 ``CalledProcessError``。"""
    completed = subprocess.run(cmd, cwd=_repo_root(), check=False, env=env)
    if completed.returncode != 0:
        if label:
            print(
                f"[ci_gate] FAIL：{label} 没有通过（退出码 {completed.returncode}）。"
                "门禁到此停止。请按上面的提示修好，再提交。",
                file=sys.stderr,
            )

        raise subprocess.CalledProcessError(completed.returncode, cmd)


def _run_warn(cmd: list[str], *, label: str) -> None:
    """运行命令；退出码不是 0 也不停止，只在 stderr 打印 [ci_gate] WARN。"""
    completed = subprocess.run(cmd, cwd=_repo_root(), check=False)
    if completed.returncode != 0:
        print(
            f"[ci_gate] WARN：{label} 没有通过（退出码 {completed.returncode}），"
            "但不会停止门禁。请按上面的提示同步源码和文档，再提交。",
            file=sys.stderr,
        )


def _resolve_node_redteam_cmd(node_version: str) -> list[str]:
    """按 ``node`` / ``fnm`` 哪个可用，返回运行 i18n red-team 的命令；都没有就返回空列表。"""
    if _has_cmd("node"):
        return ["node", "scripts/red_team_i18n_runtime.mjs", "--quiet"]
    if _has_cmd("fnm"):
        return [
            "fnm",
            "exec",
            "--using",
            node_version,
            "--",
            "node",
            "scripts/red_team_i18n_runtime.mjs",
            "--quiet",
        ]
    return []


def _cleanup_vscode_vsix() -> int:
    """清理 VS Code 扩展打包产物（避免 .vsix 污染 CI/工作区）"""
    vs_dir = _repo_root() / "packages" / "vscode"
    if not vs_dir.exists():
        return 0
    removed = 0
    for p in vs_dir.glob("*.vsix"):
        try:
            p.unlink()
            removed += 1
        except FileNotFoundError:
            pass
    return removed


def _main_impl(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(
        description=(
            "本地与 CI 共用的门禁，依次运行：uv sync、ruff、ty、i18n 检查、品牌色检查、"
            "API 文档检查、版本号检查、压缩与预压缩检查、pytest、i18n red-team。"
            "加 --with-vscode 还会运行 VS Code 扩展检查。"
        ),
    )
    parser.add_argument(
        "--ci",
        action="store_true",
        help="CI 模式：依赖用 --frozen 锁定；ruff format、压缩和预压缩只检查，不改文件",
    )
    parser.add_argument(
        "--with-coverage",
        action="store_true",
        help="pytest 生成覆盖率（--cov=src/ai_intervention_agent --cov-report=xml --cov-report=term-missing）",
    )
    parser.add_argument(
        "--with-vscode",
        action="store_true",
        help="额外运行 VS Code 扩展门禁：npm run vscode:check（需要 npm；或在 fnm 环境下自动尝试 fnm exec）",
    )
    parser.add_argument(
        "--skip-version-check",
        action="store_true",
        help=(
            "跳过内置 bump_version.py --check。仅供 workflow 已在同一 job 前置"
            "执行过该检查时使用，避免重复 gate；本地默认不要跳过。"
        ),
    )
    parser.add_argument(
        "--node-version",
        default="v24.14.0",
        help="当 npm 不可用但 fnm 可用时，使用该 Node 版本执行（默认 v24.14.0，与 CI 对齐）",
    )
    args = parser.parse_args(argv)

    if args.ci:
        # 门禁里每个 ``uv run`` 都继承这个变量，一律不改 ``uv.lock``。只给 ``uv sync`` 加
        # ``--frozen`` 不够：本机的 uv 配置若把 PyPI 镜像设为默认索引，不带 ``--frozen``
        # 的 ``uv run`` 会重新解析，把整份锁文件改写成镜像地址。
        os.environ["UV_FROZEN"] = "1"

    sync_cmd = ["uv", "sync", "--all-groups"]
    if args.ci:
        sync_cmd.append("--frozen")
    _run(sync_cmd)

    # ruff：本地默认 format（修复），CI 默认 check-only
    if args.ci:
        _run(["uv", "run", "ruff", "format", "--check", "."])
    else:
        _run(["uv", "run", "ruff", "format", "."])

    _run(["uv", "run", "ruff", "check", "."])
    _run(["uv", "run", "ty", "check", "."])

    _run(["uv", "run", "python", "scripts/check_i18n_locale_parity.py"])

    _run(["uv", "run", "python", "scripts/check_locales.py"])
    _run(["uv", "run", "python", "scripts/check_i18n_html_coverage.py"])
    _run(["uv", "run", "python", "scripts/check_i18n_js_no_cjk.py", "--scope", "all"])
    _run(["uv", "run", "python", "scripts/check_i18n_ts_no_cjk.py"])
    _run(["uv", "run", "python", "scripts/check_i18n_duplicate_values.py"])
    _run(["uv", "run", "python", "scripts/gen_pseudo_locale.py", "--check"])

    _run(["uv", "run", "python", "scripts/check_i18n_orphan_keys.py"])

    _run(["uv", "run", "python", "scripts/gen_i18n_types.py", "--check"])

    _run(["uv", "run", "python", "scripts/check_i18n_param_signatures.py", "--strict"])

    _run(["uv", "run", "python", "scripts/check_i18n_locale_shape.py"])

    _run(["uv", "run", "python", "scripts/check_brand_color_consistency.py", "--quiet"])

    _run(
        ["uv", "run", "python", "scripts/generate_docs.py", "--lang", "en", "--check"],
        label="docs/api/ (English)",
    )
    _run(
        [
            "uv",
            "run",
            "python",
            "scripts/generate_docs.py",
            "--lang",
            "zh-CN",
            "--check",
        ],
        label="docs/api.zh-CN/ (Chinese)",
    )

    if not args.skip_version_check:
        _run(["uv", "run", "python", "scripts/bump_version.py", "--check"])

    minify_cmd = ["uv", "run", "python", "scripts/minify_assets.py"]
    precompress_cmd = ["uv", "run", "python", "scripts/precompress_static.py"]
    if args.ci:
        minify_cmd.append("--check")
        precompress_cmd.append("--check")
    _run(minify_cmd)
    _run(precompress_cmd)

    pytest_cmd = [
        "uv",
        "run",
        "pytest",
        "-q",
        "-o",
        "log_cli=false",
        "-n",
        "4",
        "--dist=loadfile",
    ]
    if args.with_coverage:
        pytest_cmd += [
            "--cov=src/ai_intervention_agent",
            "--cov-report=xml",
            "--cov-report=term-missing",
        ]
    pytest_env = None
    if args.with_coverage:
        pytest_env = os.environ.copy()
        pytest_env["AIIA_CI_GATE_WITH_COVERAGE"] = "1"
    _run(pytest_cmd, env=pytest_env)

    node_cmd = _resolve_node_redteam_cmd(str(args.node_version))
    if node_cmd:
        _run(node_cmd)
    elif os.environ.get("AIIA_SKIP_NODE_REDTEAM") == "1":
        print(
            "[ci_gate] 跳过：已设置 AIIA_SKIP_NODE_REDTEAM=1，"
            "不运行 i18n red-team 检查（scripts/red_team_i18n_runtime.mjs）。"
            "装好 Node 或 fnm 后，去掉这个变量再跑一次。",
            file=sys.stderr,
        )
    else:
        # ``AIIA_SKIP_NODE_REDTEAM=1 make ci`` 可以跳过这一步。
        raise RuntimeError(
            "找不到 node 和 fnm，所以跑不了 i18n red-team 检查"
            "（scripts/red_team_i18n_runtime.mjs）。"
            "请安装 Node.js（推荐 v24.14.0，和 CI 一致），或用 fnm 管理 Node。"
            "确实不想装时，可以设环境变量 AIIA_SKIP_NODE_REDTEAM=1 跳过这一步。"
            "CI 的 workflow 不设置这个变量，所以 CI 里这一步总会运行。"
        )

    if args.with_vscode:
        _cleanup_vscode_vsix()

        cmd: list[str]
        if _has_cmd("npm"):
            cmd = ["npm", "run", "vscode:check"]
        elif _has_cmd("fnm"):
            cmd = [
                "fnm",
                "exec",
                "--using",
                str(args.node_version),
                "--",
                "npm",
                "run",
                "vscode:check",
            ]
        else:
            raise RuntimeError(
                "找不到 npm 和 fnm。请安装 Node.js（含 npm），或用 fnm 管理 Node。"
            )

        if sys.platform.startswith("linux") and not os.environ.get("DISPLAY"):
            if _has_cmd("xvfb-run"):
                cmd = ["xvfb-run", "-a", *cmd]
            else:
                raise RuntimeError(
                    "这台 Linux 没有 DISPLAY，又找不到 xvfb-run。"
                    "请安装 xvfb，或自己用 xvfb-run 运行 vscode:check。"
                )

        try:
            _run(cmd)
        finally:
            _cleanup_vscode_vsix()

    return 0


def main(argv: list[str]) -> int:
    """入口包装：把常见的失败变成一行提示和退出码，不打印整段 traceback。"""
    try:
        return _main_impl(argv)
    except subprocess.CalledProcessError as e:
        print(
            f"命令失败：{e.cmd}（退出码 {e.returncode}）",
            file=sys.stderr,
        )
        return int(e.returncode or 1)
    except RuntimeError as e:
        print(str(e), file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
