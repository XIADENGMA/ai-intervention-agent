"""``packages/vscode/`` 下项目自有的 ``.js`` 文件不得含 ``console.log(``。

vendor 在固定 allow-list；未分类的新 ``.js`` 默认按 project-owned 严格要求。
跳过 ``node_modules``、``.vscode-test/``、``test/*.js`` 与 ``dist/``/``out/``。
其它 ``console.*`` 级别不受本文件限制。
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
VSCODE_DIR = REPO_ROOT / "packages" / "vscode"

PROJECT_OWNED_FILES: tuple[str, ...] = (
    "i18n.js",
    "tri-state-panel-bootstrap.js",
    "tri-state-panel-loader.js",
    "tri-state-panel.js",
    "webview-state.js",
    # 无 console.* 调用的自有文件也列入，避免被 forward-compat 判为未分类。
    "webview-notify-core.js",
    "webview-helpers.js",
    "webview-settings-ui.js",
    "webview-ui.js",
    "slash-commands.js",
    "prism-bootstrap.js",
    "code-highlight.js",
)

VENDOR_ALLOW_FILES: tuple[str, ...] = (
    "lottie.min.js",
    "marked.min.js",
    "prism.min.js",
    "mathjax/tex-mml-svg.js",
    "prism-components/prism-bash.min.js",
    "prism-components/prism-c.min.js",
    "prism-components/prism-cpp.min.js",
    "prism-components/prism-go.min.js",
    "prism-components/prism-java.min.js",
    "prism-components/prism-json.min.js",
    "prism-components/prism-markdown.min.js",
    "prism-components/prism-markup-templating.min.js",
    "prism-components/prism-php.min.js",
    "prism-components/prism-python.min.js",
    "prism-components/prism-ruby.min.js",
    "prism-components/prism-rust.min.js",
    "prism-components/prism-shell-session.min.js",
    "prism-components/prism-sql.min.js",
    "prism-components/prism-typescript.min.js",
    "prism-components/prism-yaml.min.js",
)

SKIP_DIR_FRAGMENTS: tuple[str, ...] = (
    ".vscode-test",
    "node_modules",
    # 编译产物 ``dist/``/``out/`` 由 TS 源把关，本测试只扫纳入版本库的 webview ``.js``。
    "/dist/",
    "/out/",
)

# test/*.js 单元测试不参与本 invariant：测试代码偶尔需要 console.log。
SKIP_PATH_PREFIXES: tuple[str, ...] = ("test/",)

CONSOLE_LOG_RE = re.compile(r"\bconsole\.log\s*\(")


def _list_vscode_js_files() -> list[Path]:
    """枚举 packages/vscode/ 下所有 *.js，跳过 fixture / node_modules / test/。

    返回相对路径 Path（相对 VSCODE_DIR），按字典序稳定。
    """
    out: list[Path] = []
    for f in sorted(VSCODE_DIR.rglob("*.js")):
        if not f.is_file():
            continue
        rel = f.relative_to(VSCODE_DIR)
        rel_str = str(rel).replace("\\", "/")
        # 用 `/{frag}/` 形式匹配中间目录段，避免文件名误中（例如
        # `.vscode-test` 在 fragment 中带斜杠包装）。SKIP_DIR_FRAGMENTS
        # 中的条目本身可以带或不带斜杠，靠下面的统一包装兜底。
        guarded = "/" + rel_str + "/"
        if any(
            (frag if frag.startswith("/") else f"/{frag}/") in guarded
            for frag in SKIP_DIR_FRAGMENTS
        ):
            continue
        if any(rel_str.startswith(p) for p in SKIP_PATH_PREFIXES):
            continue
        out.append(rel)
    return out


def _count_console_log(rel_path: Path) -> int:
    abs_path = VSCODE_DIR / rel_path
    text = abs_path.read_text(encoding="utf-8")
    return len(CONSOLE_LOG_RE.findall(text))


class TestProjectOwnedZeroConsoleLog(unittest.TestCase):
    """1. 每个 project-owned 文件个体上 `console.log` 计数为 0。"""

    def test_each_project_owned_has_zero_console_log(self) -> None:
        for fname in PROJECT_OWNED_FILES:
            rel = Path(fname)
            with self.subTest(file=fname):
                abs_path = VSCODE_DIR / rel
                self.assertTrue(
                    abs_path.is_file(),
                    f"PROJECT_OWNED_FILES references missing file: {fname}",
                )
                count = _count_console_log(rel)
                self.assertEqual(
                    count,
                    0,
                    (
                        f"{fname} has {count} `console.log(` calls; "
                        "project-owned files require zero. If intentional, "
                        "use `console.debug(...)` or guard with "
                        "`if (DEBUG) {...}`."
                    ),
                )


class TestVendorAllowList(unittest.TestCase):
    """2. vendor allow-list 文件存在且严格保留（catch typo / 删除）。"""

    def test_all_vendor_files_exist(self) -> None:
        for fname in VENDOR_ALLOW_FILES:
            rel = Path(fname)
            with self.subTest(vendor_file=fname):
                self.assertTrue(
                    (VSCODE_DIR / rel).is_file(),
                    (
                        f"VENDOR_ALLOW_FILES references missing file: "
                        f"{fname}. If the file was renamed / removed, "
                        "update VENDOR_ALLOW_FILES; if it was promoted "
                        "to project-owned (rare), move to "
                        "PROJECT_OWNED_FILES instead."
                    ),
                )


class TestForwardCompatStrictDefault(unittest.TestCase):
    """3. 未来加入的 .js 文件如果两个 list 都不在，必须被发现（强制分类）。"""

    def test_no_unclassified_js_files_present(self) -> None:
        observed = {str(p).replace("\\", "/") for p in _list_vscode_js_files()}
        classified = set(PROJECT_OWNED_FILES) | set(VENDOR_ALLOW_FILES)
        unclassified = sorted(observed - classified)
        if unclassified:
            self.fail(
                "Found new packages/vscode/*.js files not yet classified "
                "as PROJECT_OWNED or VENDOR_ALLOW:\n  "
                + "\n  ".join(unclassified)
                + (
                    "\n\nAdd each to PROJECT_OWNED_FILES (zero "
                    "`console.log` enforced) or VENDOR_ALLOW_FILES "
                    "(no enforcement, third-party code). Do not skip this "
                    "test: new webview JS must be classified before merge."
                )
            )


class TestNoAccidentalSkipOfTestFiles(unittest.TestCase):
    """4. 跳过逻辑确实只跳过 fixture / test/，不会误跳过 project-owned。"""

    def test_skip_logic_does_not_swallow_project_owned(self) -> None:
        listed = {str(p).replace("\\", "/") for p in _list_vscode_js_files()}
        for fname in PROJECT_OWNED_FILES:
            with self.subTest(file=fname):
                self.assertIn(
                    fname,
                    listed,
                    (
                        f"{fname} is in PROJECT_OWNED_FILES but was not "
                        "returned by _list_vscode_js_files(). Check "
                        "SKIP_DIR_FRAGMENTS / SKIP_PATH_PREFIXES — they "
                        "may be over-broad."
                    ),
                )

    def test_skip_logic_does_skip_vscode_test_fixtures(self) -> None:
        """`.vscode-test/` 下面有几百个 vendored node_modules，扫描它们会
        显著拖慢测试且毫无意义。验证 SKIP_DIR_FRAGMENTS 真的跳过了。"""
        listed = {str(p).replace("\\", "/") for p in _list_vscode_js_files()}
        leaked = [
            p
            for p in listed
            if ".vscode-test" in p
            or "node_modules" in p
            or p.startswith(("dist/", "out/"))
        ]
        self.assertEqual(
            leaked,
            [],
            (
                "_list_vscode_js_files() leaked files from skip dirs: "
                f"{leaked!r}. SKIP_DIR_FRAGMENTS is not being applied."
            ),
        )


class TestModuleDocstringCount(unittest.TestCase):
    """``PROJECT_OWNED_FILES`` 须包含模块文档列出的自有文件。"""

    def test_project_owned_count_matches_docstring_claim(self) -> None:
        """下列自有文件必须仍在 ``PROJECT_OWNED_FILES`` 中。"""
        core_documented = {
            "i18n.js",
            "tri-state-panel-bootstrap.js",
            "tri-state-panel-loader.js",
            "tri-state-panel.js",
            "webview-state.js",
        }
        owned_set = set(PROJECT_OWNED_FILES)
        missing = core_documented - owned_set
        self.assertEqual(
            missing,
            set(),
            (
                "Project-owned files listed in this module docstring are "
                f"missing from PROJECT_OWNED_FILES: {missing!r}. Re-add "
                "them so the invariant continues to guard them."
            ),
        )


if __name__ == "__main__":
    unittest.main()
