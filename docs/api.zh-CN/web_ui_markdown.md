# web_ui_markdown

> 英文 signature-only 版本（仅函数 / 类签名速查）：[`docs/api/web_ui_markdown.md`](../api/web_ui_markdown.md)

Python-Markdown 扩展：原始 HTML 一律当文字显示，只有 ``<br>`` 是换行（R1058）。

为什么需要
----------
同一条 agent 消息有三个渲染器：浏览器页面和 VS Code 面板的兜底渲染器（都是 ``marked``），以及服务端的
Python-Markdown（面板平时显示它生成的 HTML）。它们对原始 HTML 的态度各不相同：

* 页面和面板兜底把行内标签丢掉（``Press <kbd>Esc</kbd> to stop`` 只剩 ``Press Esc to stop``），还把一段块级 HTML
  连同它后面直到下一个空行的文字整个吞掉（``<div class="x">hi</div>`` 的示例整个不见了）；
* 服务端原样放行：``<script>``、``<img onerror>``、``<meta http-equiv=refresh>`` 都会进到 ``prompt_html``
  （页面从来不显示这份 HTML——R767，面板自己再用 ``sanitizePromptHtml`` 净化一遍）。

现在三处一致：原始 HTML 的每个标签、注释、声明和处理指令都是**文字**，按作者写的样子显示（标签周围和
标签之间的 Markdown 照常生效，标签自己里面的字符不会被当成 Markdown）；只有 ``<br>`` / ``<br/>`` /
``<br />``（不分大小写）是换行。带属性的 ``<br class=x>`` 不算，仍是文字。

做法
----
Python-Markdown 里有两处放行原始 HTML：

* 预处理器 ``html_block``：把块级 HTML 摘出来存进 ``htmlStash``，最后原样吐回；
* 行内模式 ``html``：把行内的标签、注释、处理指令、CDATA 存进 ``htmlStash``，同样原样吐回。

本扩展注销 ``html_block``（块级 HTML 的行就是普通段落，它里面的 Markdown 照常生效），并把 ``html`` 换成
一个**匹配同样内容、但把它当文字**的模式：匹配到的标签作为一个不可分割的文字节点留在树里，序列化时 ``<``、
``>``、``&`` 自然被转义。"不可分割"和 ``marked`` 把一个标签当一个整体一致：标签里的 ``*``、``&lt;`` 按字面
显示，不会被当成强调或实体。围栏代码、代码块等把自己生成的 HTML 放进同一个 ``htmlStash``，那条路不受影响
（占位符由 ``raw_html`` 后处理器换回，它还在）。``md_in_html`` 扩展（让 ``<div markdown="1">`` 里的
Markdown 生效）不再有意义，已从 ``web_ui._MD_EXTENSIONS`` 里去掉。

``<br>`` 单独注册成一个行内模式，优先级 95：在 ``backtick``（190）之后，所以代码片段里的 ``<br>`` 仍是
文字；在上面那个"标签当文字"的模式（90）之前，所以 ``<br>`` 先被它认走。

扩展由 ``web_ui._MD_EXTENSIONS`` 里的名字 ``ai_intervention_agent.web_ui_markdown:RawHtmlAsTextExtension``
按需加载（Python-Markdown 支持 ``模块:类`` 写法），所以 ``web_ui`` 不会在导入时就把 ``markdown`` 拉进来（R26.3）。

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
