# web_ui_markdown

> 英文 signature-only 版本（仅函数 / 类签名速查）：[`docs/api/web_ui_markdown.md`](../api/web_ui_markdown.md)

Python-Markdown 扩展：原始 HTML 一律当文字显示，只有 ``<br>`` 是换行。

浏览器 ``marked`` 与面板兜底会吞掉或剥掉行内/块级 HTML；服务端 Python-Markdown 也曾原样
放行危险标签。本扩展与前端对齐：标签、注释、声明按作者字面显示；仅 ``<br>`` / ``<br/>`` /
``<br />``（不分大小写，无属性）输出换行。

注销 ``html_block``，用 ``_TagAsTextProcessor`` 替换默认 ``html`` 行内模式；``<br>`` 单独
注册为优先级 95 的行内模式。通过 ``web_ui._MD_EXTENSIONS`` 懒加载。

## 类

### `class _ShownTag`

一个标签按 HTML 输出的样子（已转义）；``raw`` 是作者写的原样，供外层标签还原。

#### 方法

### `class _TagAsTextProcessor`

Python-Markdown 的 ``html`` 行内模式，只是匹配到的标签不放行，而是当文字留下。

#### 方法

##### `unescape(self, text: str) -> str`

##### `handleMatch(self, m: re.Match[str], data: str) -> tuple[_ShownTag | None, int | None, int | None]`

### `class _BreakTagProcessor`

把一个 ``<br>`` 标签变成 ``<br />`` 元素。

#### 方法

##### `handleMatch(self, m: re.Match[str], data: str) -> tuple[etree.Element, int, int]`

### `class RawHtmlAsTextExtension`

原始 HTML 当文字显示，只有 ``<br>`` 是换行。

#### 方法

##### `extendMarkdown(self, md: Markdown) -> None`
