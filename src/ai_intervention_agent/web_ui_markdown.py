"""Python-Markdown 扩展：原始 HTML 一律当文字显示，只有 ``<br>`` 是换行。

浏览器 ``marked`` 与面板兜底会吞掉或剥掉行内/块级 HTML；服务端 Python-Markdown 也曾原样
放行危险标签。本扩展与前端对齐：标签、注释、声明按作者字面显示；仅 ``<br>`` / ``<br/>`` /
``<br />``（不分大小写，无属性）输出换行。

注销 ``html_block``，用 ``_TagAsTextProcessor`` 替换默认 ``html`` 行内模式；``<br>`` 单独
注册为优先级 95 的行内模式。通过 ``web_ui._MD_EXTENSIONS`` 懒加载。
"""

from __future__ import annotations

import re
import xml.etree.ElementTree as etree

from markdown import Extension, Markdown, util
from markdown.inlinepatterns import HTML_RE, HtmlInlineProcessor, InlineProcessor
from markdown.util import code_escape

# ``<br>``、``<br/>``、``<br />``，不分大小写
_BREAK_TAG = r"(?i:<br\s*/?>)"


class _ShownTag(str):
    """一个标签按 HTML 输出的样子（已转义）；``raw`` 是作者写的原样，供外层标签还原。"""

    raw: str

    def __new__(cls, raw: str) -> _ShownTag:
        # code_escape：Python-Markdown 的序列化器不转义"像实体的 &"（&lt; 会照原样输出，浏览器把它显示成 <），
        # 所以标签里写的 &lt; 要先变成 &amp;lt;，读者才能看到作者写的那 4 个字符（围栏代码也是这样做的）
        shown = super().__new__(cls, code_escape(raw))
        shown.raw = raw
        return shown


class _TagAsTextProcessor(HtmlInlineProcessor):
    """Python-Markdown 的 ``html`` 行内模式，只是匹配到的标签不放行，而是当文字留下。"""

    def _stashed_nodes(self) -> dict[str, object]:
        try:
            if self.md is not None:
                return getattr(self.md.treeprocessors["inline"], "stashed_nodes", {})
        except KeyError:  # pragma: no cover
            pass
        return {}

    def unescape(self, text: str) -> str:
        # 同一个模式会在替换之后对剩下的文本再匹配一次，``<t<t>>`` 里第一个标签已经是占位符，外层又匹配上了：
        # 外层要的是作者写的原样，不是内层已转义的输出
        stash = self._stashed_nodes()

        def raw_of_shown_tag(m: re.Match[str]) -> str:
            value = stash.get(m.group(1))
            return value.raw if isinstance(value, _ShownTag) else m.group(0)

        return super().unescape(util.INLINE_PLACEHOLDER_RE.sub(raw_of_shown_tag, text))

    def handleMatch(  # ty: ignore[invalid-method-override]
        self, m: re.Match[str], data: str
    ) -> tuple[_ShownTag | None, int | None, int | None]:
        # 占位符的字符也能被标签的正则吃进去：``<p<BR>>`` 里 ``<BR>`` 先被换成占位符，``<p`` 加占位符加
        # ``>`` 又像一个标签。里面是元素（换行、代码片段……）的，不当标签，和 marked 一样留成 ``<p``、换行、``>``
        stash = self._stashed_nodes()
        for placeholder in util.INLINE_PLACEHOLDER_RE.findall(m.group(1)):
            if isinstance(stash.get(placeholder), etree.Element):
                return None, None, None
        # 和父类一样先还原标签里已被别的模式换成占位符的部分（例如转义字符），再返回文字本身；
        # 父类这里接着把它存进 htmlStash，换回原样的 HTML；这里不存，直接返回文字
        text = self.backslash_unescape(self.unescape(m.group(1)))
        return _ShownTag(text), m.start(0), m.end(0)


class _BreakTagProcessor(InlineProcessor):
    """把一个 ``<br>`` 标签变成 ``<br />`` 元素。"""

    def handleMatch(
        self, m: re.Match[str], data: str
    ) -> tuple[etree.Element, int, int]:
        return etree.Element("br"), m.start(0), m.end(0)


class RawHtmlAsTextExtension(Extension):
    """原始 HTML 当文字显示，只有 ``<br>`` 是换行。"""

    def extendMarkdown(self, md: Markdown) -> None:
        # strict=False：万一某个 Python-Markdown 版本改了这两个名字，渲染照常进行（测试会先报警），
        # 而不是让每一次渲染都抛 ValueError
        md.preprocessors.deregister("html_block", strict=False)
        md.inlinePatterns.deregister("html", strict=False)
        md.inlinePatterns.register(_TagAsTextProcessor(HTML_RE, md), "tag_as_text", 90)
        md.inlinePatterns.register(_BreakTagProcessor(_BREAK_TAG, md), "break_tag", 95)
