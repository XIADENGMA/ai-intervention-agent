"""
发布前检查：未推送的 ``v*.*.*`` tag 数量是否在 GitHub 单次 push 限制内。

背景
----

GitHub 对 ``push.tags`` 有一条文档外限制：一次 push 超过 3 个 tag 时，
不会为 tag 生成 webhook event。``release.yml`` 依赖该事件；push 表面成功，
但 Release workflow、PyPI、Open VSX 等下游可能完全不触发，且 UI 无报错。

v1.5.24（2026-05-05）曾复现：4 个未推送 tag 随 ``git push --follow-tags``
一次推出后，远端有 tag 却无 Release run。修复是逐个 ``git push origin <tag>``。

行为
----

- 列出本地与远端（默认 ``origin``，用 ``--remote`` 改）上的 ``v*.*.*`` tag（SemVer 形态）。
- 未推送数 = 本地集合减远端集合。
- 0 个：OK（exit 0）。
- 1 到阈值个（默认 3，``--threshold`` 可改）：OK，可 ``git push --follow-tags``。
- 超过阈值：FAIL（exit 1），stderr 打印逐个推送命令。

远端列表用 ``git ls-remote --tags``，避免本地 fetch 快照过时。

用法：发布前 ``uv run python scripts/check_tag_push_safety.py``，或写入
``pre-push`` hook。CI 不 push tag，故不放进 ``ci_gate.py``。

可选 ``--check-cve``：用 ``gh api`` 查 open 的 Dependabot alert。

退出码：0 安全；1 超阈值或 CVE 阻断；2 git/网络等环境问题，或 ``--threshold`` 为负数。
``--check-cve`` 查不了时（没有 ``gh``、认不出远端仓库、查询失败）只打印 WARNING 并跳过，
退出码仍由 tag 检查决定。
"""

from __future__ import annotations

import argparse
import json
import re
import shutil
import subprocess
import sys
from pathlib import Path
from typing import Any

_SEMVER_TAG_RE = re.compile(
    r"^v\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?(?:\+[0-9A-Za-z.-]+)?$"
)


_DEFAULT_BLOCKING_SEVERITIES: frozenset[str] = frozenset({"critical", "high"})

# GitHub 单次 push 最多带 3 个 tag，再多就不为 tag 生成 webhook event。
_GITHUB_TAG_PUSH_LIMIT = 3


def _repo_root() -> Path:
    return Path(__file__).resolve().parents[1]


def _run_git(args: list[str]) -> str:
    """运行 git 子命令，返回 stdout（utf-8 解码）。失败抛 ``subprocess.CalledProcessError``。"""
    result = subprocess.run(
        ["git", *args],
        cwd=_repo_root(),
        check=True,
        capture_output=True,
        text=True,
        encoding="utf-8",
    )
    return result.stdout


def _list_local_v_tags() -> set[str]:
    """返回本地所有 ``v*.*.*`` tag（严格 SemVer 形态）的集合。"""
    out = _run_git(["tag", "-l", "v*.*.*"])
    tags: set[str] = set()
    for line in out.splitlines():
        name = line.strip()
        if not name:
            continue
        if _SEMVER_TAG_RE.match(name):
            tags.add(name)
    return tags


def _list_remote_v_tags(remote: str = "origin") -> set[str]:
    """返回 ``remote`` 上所有 ``v*.*.*`` tag（严格 SemVer 形态）的集合。"""
    out = _run_git(["ls-remote", "--tags", remote])
    tags: set[str] = set()
    for line in out.splitlines():
        line = line.strip()
        if not line:
            continue

        parts = line.split("\t", maxsplit=1)
        if len(parts) != 2:
            continue
        ref = parts[1].strip()
        if not ref.startswith("refs/tags/"):
            continue
        name = ref[len("refs/tags/") :]
        name = name.removesuffix("^{}")
        if _SEMVER_TAG_RE.match(name):
            tags.add(name)
    return tags


def _semver_key(tag: str) -> tuple[int, int, int, str]:
    """把 ``vMAJOR.MINOR.PATCH[-PRE]`` 拆成可排序的 key。"""
    body = tag[1:]
    pre = ""
    if "-" in body:
        body, pre = body.split("-", 1)
    parts = body.split(".")
    if len(parts) != 3:
        return (0, 0, 0, pre)
    try:
        return (int(parts[0]), int(parts[1]), int(parts[2]), pre)
    except ValueError:
        return (0, 0, 0, pre)


def _parse_origin_owner_repo(remote: str = "origin") -> tuple[str, str] | None:
    """从 ``git remote get-url <remote>`` 反解出 ``(owner, repo)``。"""
    try:
        out = _run_git(["remote", "get-url", remote]).strip()
    except (subprocess.CalledProcessError, FileNotFoundError):
        return None

    ssh_m = re.match(r"^git@github\.com:([^/]+)/(.+?)(?:\.git)?$", out)
    if ssh_m:
        return (ssh_m.group(1), ssh_m.group(2))

    https_m = re.match(r"^https?://github\.com/([^/]+)/(.+?)(?:\.git)?/?$", out)
    if https_m:
        return (https_m.group(1), https_m.group(2))

    return None


def _gh_available() -> bool:
    """``gh`` CLI 是否在 PATH 中。"""
    return shutil.which("gh") is not None


def _query_open_alerts(
    owner: str, repo: str, blocking_severities: frozenset[str]
) -> list[dict[str, Any]] | None:
    """通过 ``gh api`` 拉 open Dependabot alerts。"""
    cmd = [
        "gh",
        "api",
        "--paginate",
        f"repos/{owner}/{repo}/dependabot/alerts",
        "--jq",
        '.[] | select(.state == "open") | {'
        "number, severity: .security_vulnerability.severity, "
        "package: .security_vulnerability.package.name, "
        "ghsa: .security_advisory.ghsa_id, "
        "summary: .security_advisory.summary"
        "}",
    ]
    try:
        result = subprocess.run(
            cmd,
            check=True,
            capture_output=True,
            text=True,
            timeout=30,
        )
    except (
        subprocess.CalledProcessError,
        subprocess.TimeoutExpired,
        FileNotFoundError,
    ):
        return None

    alerts: list[dict[str, Any]] = []
    for line in result.stdout.splitlines():
        line = line.strip()
        if not line:
            continue
        try:
            item = json.loads(line)
        except json.JSONDecodeError:
            continue
        sev = item.get("severity")
        if isinstance(sev, str) and sev.lower() in blocking_severities:
            alerts.append(item)
    return alerts


def _check_cve_gate(
    *,
    remote: str = "origin",
    blocking_severities: frozenset[str] = _DEFAULT_BLOCKING_SEVERITIES,
) -> tuple[int, list[dict[str, Any]] | None]:
    """运行 CVE gate 检查。"""
    if not _gh_available():
        print(
            "WARNING: 没有安装 `gh`，跳过 CVE gate。"
            "要启用 CVE 阻断，请运行 `brew install gh`，或参见 "
            "https://cli.github.com/。",
            file=sys.stderr,
        )
        return 2, None

    owner_repo = _parse_origin_owner_repo(remote)
    if owner_repo is None:
        print(
            f"WARNING: 无法从 remote {remote!r} 解析 owner/repo（"
            "可能是非 GitHub 仓库或 URL 形态不识别），跳过 CVE gate。",
            file=sys.stderr,
        )
        return 2, None

    owner, repo = owner_repo
    alerts = _query_open_alerts(owner, repo, blocking_severities)
    if alerts is None:
        print(
            f"WARNING: 无法从 `gh api repos/{owner}/{repo}/dependabot/"
            "alerts` 拉取 Dependabot alerts（可能是 `gh auth login` 未做、"
            "网络问题或 Dependabot 未启用），跳过 CVE gate。",
            file=sys.stderr,
        )
        return 2, None

    if not alerts:
        sev_label = "/".join(sorted(blocking_severities))
        print(f"OK：0 个 open {sev_label} 级 Dependabot alert，CVE gate 通过。")
        return 0, []

    print(
        f"FAIL：发现 {len(alerts)} 个阻断级 Dependabot alert：",
        file=sys.stderr,
    )
    for alert in alerts:
        num = alert.get("number")
        sev = alert.get("severity", "?")
        pkg = alert.get("package", "?")
        ghsa = alert.get("ghsa", "?")
        summary = alert.get("summary", "")
        print(f"  - #{num} [{sev}] {pkg}: {ghsa}: {summary}", file=sys.stderr)
    print(
        "\n修复方法：\n"
        "  gh api repos/<owner>/<repo>/dependabot/alerts       # 看每条 alert 的详情\n"
        "  env -u UV_FROZEN uv lock --default-index https://pypi.org/simple \\\n"
        "      --upgrade-package <pkg>                         # 升级依赖\n"
        "  uv sync --frozen --dev && uv run --frozen pytest -W error -q  # 验证\n"
        "\n紧急情况下可以加 --allow-cve 放行。只在确认漏洞不影响本仓库时使用。",
        file=sys.stderr,
    )
    return 1, alerts


def _check(threshold: int = _GITHUB_TAG_PUSH_LIMIT, remote: str = "origin") -> int:
    """主逻辑。返回 exit code：0=OK，1=超阈值，2=git 错误。"""
    try:
        local_tags = _list_local_v_tags()
        remote_tags = _list_remote_v_tags(remote)
    except subprocess.CalledProcessError as e:
        print(
            f"git 命令失败（exit {e.returncode}）：{' '.join(e.cmd)}\n"
            f"stderr：{(e.stderr or '').strip()}",
            file=sys.stderr,
        )
        return 2
    except FileNotFoundError:
        print("找不到 git 可执行文件（PATH 中没有 git）", file=sys.stderr)
        return 2

    unpushed = sorted(local_tags - remote_tags, key=_semver_key)

    if not unpushed:
        print("OK：本地没有未推送的 v*.*.* tag。")
        return 0

    if len(unpushed) <= threshold:
        joined = ", ".join(unpushed)
        print(
            f"OK：本地有 {len(unpushed)} 个未推送 tag（{joined}），"
            f"≤ {threshold} 上限，可以用 `git push --follow-tags {remote} main` 一次推送。"
        )
        return 0

    print(
        f"FAIL：本地有 {len(unpushed)} 个未推送 v*.*.* tag（> {threshold} 上限）：",
        file=sys.stderr,
    )
    for t in unpushed:
        print(f"  - {t}", file=sys.stderr)
    if len(unpushed) > _GITHUB_TAG_PUSH_LIMIT:
        print(
            f"\nGitHub 平台限制：一次 push 超过 {_GITHUB_TAG_PUSH_LIMIT} 个 tag 时，"
            "GitHub 不会创建 webhook 事件，release.yml（on.push.tags）不会触发。"
            "PyPI、GitHub Release、Open VSX 等发布都不会发生，"
            "push 输出和 GitHub 页面也不会报错。\n"
            "参考：https://github.com/actions/runner/issues/3644\n",
            file=sys.stderr,
        )
    else:
        print(
            f"\n这个数量还没超过 GitHub 的限制（单次 push 最多 {_GITHUB_TAG_PUSH_LIMIT} 个 tag）；"
            f"是 --threshold {threshold} 把上限设得更严。\n",
            file=sys.stderr,
        )
    print("修复方法（按版本号升序逐个推送，每次 ≤ 3 个）：", file=sys.stderr)
    print("  # 推荐：一次只推 1 个，最稳妥", file=sys.stderr)
    for t in unpushed:
        print(f"  git push {remote} {t}", file=sys.stderr)
    print(
        f"\n或者：先 `git push {remote} main` 推提交，再逐个推 tag。",
        file=sys.stderr,
    )
    return 1


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(
        description=(
            "发布前 tag 推送安全检查：检测本地有多少 v*.*.* tag 尚未推送到远端（默认 origin）。"
            "GitHub 单次 push 超过 3 个 tag 时不会触发 webhook events，Release workflow 静默不触发。"
            "未推送数超过 --threshold（默认 3）时，本脚本以退出码 1 结束。"
        ),
    )
    parser.add_argument(
        "--threshold",
        type=int,
        default=_GITHUB_TAG_PUSH_LIMIT,
        help=(
            "允许一次性 push 的 tag 上限（默认 3，与 GitHub 平台硬限制对齐）。"
            "超过这个数量将报错。"
        ),
    )
    parser.add_argument(
        "--remote",
        default="origin",
        help="目标 remote 名称（默认 origin）",
    )
    parser.add_argument(
        "--check-cve",
        action=argparse.BooleanOptionalAction,
        default=False,
        help=(
            "额外检查 Dependabot 上还没关闭的 CVE 告警（默认只看 critical 和 high），"
            "有一条就拦截 push。需要已登录的 `gh`，且仓库开启了 Dependabot。"
            "默认不检查，加 --check-cve 开启。"
        ),
    )
    parser.add_argument(
        "--allow-cve",
        action="store_true",
        default=False,
        help=(
            "紧急放行开关：即使 --check-cve 发现会拦截 push 的漏洞，也放行。"
            "只在确认漏洞不影响本仓库时使用（例如传递依赖里用不到的部分），"
            "并在提交说明里写出放行的理由。"
        ),
    )
    parser.add_argument(
        "--cve-severity",
        action="append",
        choices=["critical", "high", "medium", "low"],
        default=None,
        help=(
            "选择会拦截 push 的 CVE 严重级，可多次传入。默认是 critical 和 high。"
            "传了本选项后，只有你列出的级别会拦截，默认值不再生效："
            "只写 --cve-severity critical 就放宽到 critical；"
            "要在默认之外再拦截 medium，写 "
            "--cve-severity critical --cve-severity high --cve-severity medium。"
        ),
    )
    args = parser.parse_args(argv)

    if args.threshold < 0:
        print("--threshold 不能为负数", file=sys.stderr)
        return 2

    rc = _check(threshold=args.threshold, remote=args.remote)
    if rc != 0:
        return rc

    if args.check_cve:
        sev_filter: frozenset[str] = (
            frozenset(args.cve_severity)
            if args.cve_severity
            else _DEFAULT_BLOCKING_SEVERITIES
        )
        cve_rc, _alerts = _check_cve_gate(
            remote=args.remote, blocking_severities=sev_filter
        )
        if cve_rc == 1 and not args.allow_cve:
            return 1
        if cve_rc == 1 and args.allow_cve:
            print(
                "WARNING: 因为加了 --allow-cve，会拦截 push 的漏洞被放行。"
                "请在提交说明里写出放行的理由。",
                file=sys.stderr,
            )

    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
