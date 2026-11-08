# web_ui_markdown

> For the Chinese version with full docstrings, see: [`docs/api.zh-CN/web_ui_markdown.md`](../api.zh-CN/web_ui_markdown.md)

## Classes

### `class _ShownTag`

#### Methods

### `class _TagAsTextProcessor`

#### Methods

##### `unescape(self, text: str) -> str`

##### `handleMatch(self, m: re.Match[str], data: str) -> tuple[_ShownTag | None, int | None, int | None]`

### `class _BreakTagProcessor`

#### Methods

##### `handleMatch(self, m: re.Match[str], data: str) -> tuple[etree.Element, int, int]`

### `class RawHtmlAsTextExtension`

#### Methods

##### `extendMarkdown(self, md: Markdown) -> None`
