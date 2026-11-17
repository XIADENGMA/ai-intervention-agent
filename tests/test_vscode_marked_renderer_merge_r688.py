"""VS Code webview：``marked.use`` 合并 renderer，``setOptions`` 不得带 ``renderer``。

``setOptions`` 会整体替换 renderer，缺少 heading 等方法导致解析失败。
锁源码与 bundled marked 运行时：标题/列表/代码/表格可渲染，原生 HTML 不当成元素。
"""

from __future__ import annotations

import json
import re
import shutil
import subprocess
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[1]
WEBVIEW_UI_JS = REPO_ROOT / "packages" / "vscode" / "webview-ui.js"
MARKED_MIN_JS = REPO_ROOT / "packages" / "vscode" / "marked.min.js"


def _source() -> str:
    return WEBVIEW_UI_JS.read_text(encoding="utf-8")


def _node_available() -> bool:
    return shutil.which("node") is not None


def _extract_configure_marked_once(source: str) -> str:
    match = re.search(
        r"function configureMarkedOnce\(\) \{.*?\n  \}", source, re.DOTALL
    )
    assert match is not None, "未找到 configureMarkedOnce —— 函数被重命名后请更新本测试"
    return match.group(0)


def _extract_raw_html_as_text(source: str) -> str:
    """提取 ``rawHtmlAsText``（``configureMarkedOnce`` 调用的 HTML 转文字配置）。"""
    match = re.search(r"function rawHtmlAsText\(\) \{.*?\n  \}", source, re.DOTALL)
    assert match is not None, "未找到 rawHtmlAsText —— 函数被重命名后请更新本测试"
    return match.group(0)


def test_configure_marked_uses_use_for_renderer_merge() -> None:
    body = _extract_configure_marked_once(_source())
    assert "marked.use(" in body, (
        "禁用原生 HTML 必须走 marked.use({renderer: ...})（部分合并），"
        "不能用 setOptions 整体替换 renderer"
    )

    set_options_match = re.search(r"marked\.setOptions\(\{(.*?)\}\)", body, re.DOTALL)
    assert set_options_match is not None, (
        "configureMarkedOnce 应保留 setOptions 基础配置"
    )
    assert "renderer" not in set_options_match.group(1), (
        "setOptions 参数不得携带 renderer —— 那会把默认 Renderer 替换成"
        "缺少 heading/paragraph 等方法的裸对象，marked v5+ 解析必抛异常"
    )


@unittest.skipUnless(_node_available(), "node runtime unavailable")
def test_bundled_marked_renders_full_markdown_with_source_config() -> None:
    """用 bundled marked + 源码同款配置序列做真实解析（运行时行为验证）。"""
    configure_fn = _extract_configure_marked_once(_source())
    raw_html_fn = _extract_raw_html_as_text(_source())
    script = f"""
    global.window = {{}};
    const loaded = require({str(MARKED_MIN_JS)!r});
    const marked = global.window.marked || loaded;
    let markedOptionsConfigured = false;
    {raw_html_fn}
    {configure_fn}
    configureMarkedOnce();
    if (!markedOptionsConfigured) {{
      throw new Error('configureMarkedOnce 未成功配置 marked');
    }}
    const input = [
      '# Heading',
      '',
      '<div>raw html is shown as text</div>',
      '',
      '- item1',
      '- [ ] task item',
      '',
      '```js',
      'code();',
      '```',
      '',
      '| a | b |',
      '|---|---|',
      '| 1 | 2 |',
    ].join('\\n');
    const html = marked.parse(input);
    process.stdout.write(JSON.stringify({{ html }}));
    """
    proc = subprocess.run(
        ["node", "-e", script],
        capture_output=True,
        check=False,
        text=True,
        timeout=20,
    )
    assert proc.returncode == 0, (
        f"node exited {proc.returncode}\nstdout={proc.stdout!r}\nstderr={proc.stderr!r}"
    )
    html = json.loads(proc.stdout)["html"]

    assert "<h1>" in html, "标题必须渲染成功（修复前抛 renderer.heading 异常）"
    assert "<ul>" in html and "<li>" in html, "列表必须渲染成功"
    assert "<pre><code" in html, "代码块必须渲染成功"
    assert "<table>" in html, "GFM 表格必须渲染成功"
    # 原生 HTML 转义为文字显示，不产生元素
    assert "<div>" not in html, "原生 HTML 不得变成元素（安全语义不变）"
    assert "&lt;div&gt;raw html is shown as text&lt;/div&gt;" in html, (
        "原生 HTML 必须按作者写的样子当文字显示"
    )


if __name__ == "__main__":
    unittest.main()
