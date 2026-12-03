"""Prompts for the local image vectors: hand-written cases and a seeded grammar.

The scanner of `local_images.py` reads Markdown images and `<img>` tags out of text that an
agent wrote. Both recorders of the slice use these prompts: `local_images_scan.py` records what
the scanner finds, and `local_images_files.py` records what `prepare_prompt_images` does with the
files that the references name. A prompt that names a file uses `{tree}` for the folder of the
temporary tree, which the recorder and the Rust test fill in.

Every function is deterministic: the generators use a `random.Random` that the caller seeds.
"""

from __future__ import annotations

import random

# Destinations of the kinds that the scanner and the path rules tell apart.
DESTINATIONS = [
    "a.png",
    "./a.png",
    "../a.png",
    "sub/b.jpg",
    "a b.png",
    "a%20b.png",
    "a%2Fb.png",
    "%2e%2e/a.png",
    "~/a.png",
    "~user/a.png",
    "~",
    "file:///tmp/a.png",
    "file://localhost/tmp/a.png",
    "file://host/share/a.png",
    "FILE:///tmp/a.png",
    "https://example.com/a.png",
    "HTTP://example.com/a.png",
    "data:image/png;base64,AAAA",
    "#fragment",
    "//host/share/a.png",
    "\\\\host\\share\\a.png",
    "C:\\dir\\a.png",
    "C:/dir/a.png",
    "c:a.png",
    "a(b).png",
    "a\\(b\\).png",
    "a.png?v=1",
    "a.png#frag",
    "a.png?v=1#frag",
    "",
    " ",
    "\u00e9.png",
    "\u4e2d\u6587.png",
    "\U0001f600.png",
    "x" * 130 + ".png",
    "a.svg",
    "a.PNG",
    ".png",
    "a.",
    "dir.png/",
    "mailto:me@example.com",
    "javascript:alert(1)",
    "a:b",
    "a.b+c-d:e",
]

TITLES = [
    '"title"',
    "'title'",
    "(title)",
    '"a \\" b"',
    "'it''s'",
    '"multi\nline"',
    '""',
]

ALTS = [
    "",
    "alt",
    "an alt with spaces",
    "a [nested] alt",
    "a \\] bracket",
    "a [unclosed",
    "back\\slash",
    "`code`",
    "*em* _em_",
    "\u00e9\u4e2d\U0001f600",
    "x" * 50,
]

ATTRIBUTE_NAMES = [
    "src",
    "SRC",
    "Src",
    "s\u017frc",
    "data-src",
    "x:src",
    "x.src",
    "x-src",
    "_src",
    "\u00e9src",
    "alt",
    "ALT",
    "Alt",
    "title",
    "width",
    "height",
    "class",
    "srcset",
]

HTML_VALUES = [
    "a.png",
    "a b.png",
    "a&amp;b.png",
    "a&#46;png",
    "a&#x2e;png",
    "&lt;x&gt;.png",
    "&quot;q&quot;.png",
    "a&ampb.png",
    "a&notit;.png",
    "a&nbsp;b.png",
    "/tmp/a.png",
    "file:///tmp/a.png",
    "https://example.com/a.png",
    "",
    "\u00e9.png",
    "a\nb.png",
    "a\tb.png",
]


def pick(rng: random.Random, items: list[str]) -> str:
    return items[rng.randrange(len(items))]


def markdown_image(rng: random.Random) -> str:
    alt = pick(rng, ALTS)
    dest = pick(rng, DESTINATIONS)
    style = rng.randrange(8)
    if style == 0:
        return f"![{alt}]({dest})"
    if style == 1:
        return f"![{alt}]({dest} {pick(rng, TITLES)})"
    if style == 2:
        return f"![{alt}](<{dest}>)"
    if style == 3:
        return f"![{alt}](<{dest}> {pick(rng, TITLES)})"
    if style == 4:
        return f"![{alt}](  {dest}  )"
    if style == 5:
        return f"![{alt}](\n{dest}\n)"
    if style == 6:
        return f"![{alt}]({dest}"
    return f"![{alt}] ({dest})"


def attribute(rng: random.Random, name: str, value: str) -> str:
    style = rng.randrange(6)
    gap = rng.choice(["", " ", "\n", "\t", "  "])
    if style == 0:
        return f'{name}{gap}={gap}"{value}"'
    if style == 1:
        return f"{name}{gap}={gap}'{value}'"
    if style == 2:
        return f"{name}{gap}={gap}{value}"
    if style == 3:
        return f'{name}="{value}'
    if style == 4:
        return name
    return f"{name}={gap}"


def html_tag(rng: random.Random) -> str:
    opener = rng.choice(
        ["<img", "<img", "<IMG", "<Img", "<im g", "<\u0130mg", "<\u0131mg"]
    )
    parts = [opener]
    for _ in range(rng.randint(0, 4)):
        name = pick(rng, ATTRIBUTE_NAMES)
        parts.append(attribute(rng, name, pick(rng, HTML_VALUES + DESTINATIONS)))
    closer = rng.choice([">", ">", ">", " >", "/>", " />", "", "\n>"])
    separator = rng.choice([" ", " ", "\n", "\t", ""])
    return separator.join(parts) + closer


def fence_line(rng: random.Random) -> str:
    indent = " " * rng.choice([0, 0, 0, 1, 2, 3, 4, 5])
    mark = rng.choice(["```", "```", "~~~", "````", "~~~~", "``", "~~", "`````"])
    info = rng.choice(
        ["", "", "python", " python", "`x`", " a`b", "~", "\r", " ", "\t"]
    )
    return indent + mark + info


def inline_code(rng: random.Random) -> str:
    ticks = "`" * rng.randint(1, 4)
    body = rng.choice(["code", "a`b", " ", "![a](b.png)", "<img src=a.png>", ""])
    return ticks + body + rng.choice([ticks, ticks, "`" * rng.randint(1, 4), ""])


def word(rng: random.Random) -> str:
    return rng.choice(
        [
            "text",
            "see",
            "\u00e9t\u00e9",
            "\u4e2d\u6587",
            "\U0001f600",
            "a.png",
            "(",
            ")",
            "[",
            "]",
            "!",
            "<",
            ">",
            '"',
            "'",
            "\\",
            "\\\\",
            "&amp;",
            "`",
            "``",
            "```",
            "![",
            "](",
            "<img",
            "src=",
            "\u00a0",
            "\u2028",
        ]
    )


def escaped(rng: random.Random) -> str:
    return rng.choice(
        [
            "\\![a](b.png)",
            "\\\\![a](b.png)",
            "\\\\\\![a](b.png)",
            "\\<img src=a.png>",
            "\\\\<img src=a.png>",
            "\\\\\\<img src=a.png>",
        ]
    )


def newline(rng: random.Random) -> str:
    return rng.choice(
        ["\n", "\n", "\r\n", "\n\n", "\n \n", "\n\t\n", "\r\n\r\n", "\n\n\n"]
    )


def piece(rng: random.Random) -> str:
    roll = rng.randrange(100)
    if roll < 24:
        return markdown_image(rng)
    if roll < 40:
        return html_tag(rng)
    if roll < 52:
        return fence_line(rng) + newline(rng)
    if roll < 62:
        return inline_code(rng)
    if roll < 66:
        return escaped(rng)
    if roll < 80:
        return word(rng)
    return newline(rng)


def random_prompt(rng: random.Random, pieces: int) -> str:
    out = []
    for _ in range(pieces):
        out.append(piece(rng))
        out.append(rng.choice(["", " ", " ", "\n", ""]))
    return "".join(out)


def hand_prompts() -> list[str]:
    """Prompts that hit the rules of the scanner one by one."""
    t = "{tree}"
    prompts = [
        "",
        "no image here",
        "![a](a.png)",
        f"![a]({t}/a.png)",
        "![](a.png)",
        "![a](a.png) and ![b](b.jpg)",
        "![a](a.png)![b](b.jpg)",
        '![a](a.png "title")',
        "![a](a.png 'title')",
        "![a](a.png (title))",
        '![a](a.png "unclosed)',
        '![a](a.png "a \\" b")',
        '![a](a.png   "title"   )',
        '![a](a.png\n"title"\n)',
        "![a]( a.png )",
        "![a](\n a.png\n)",
        "![a](<a b.png>)",
        '![a](<a b.png> "t")',
        "![a](<a\nb.png>)",
        "![a](<a<b.png>)",
        "![a](<a>b.png>)",
        "![a](<a\\>b.png>)",
        "![a](<>)",
        "![a](<a.png)",
        "![a]()",
        "![a]( )",
        "![a](",
        "![a]",
        "![a",
        "![",
        "!",
        "![a] (a.png)",
        "![a](a(1).png)",
        "![a](a(1.png)",
        "![a](a)1).png)",
        "![a](a\\(1.png)",
        "![a](a\\).png)",
        "![a](a.png\\)",
        "![a [b] c](a.png)",
        "![a [b c](a.png)",
        "![a \\] b](a.png)",
        "![a \\[ b](a.png)",
        "![a \\\\](a.png)",
        "![a\\](a.png)",
        "![![inner](i.png)](o.png)",
        '![a<img src="i.png">](o.png)',
        "[![a](a.png)](https://example.com)",
        "\\![a](a.png)",
        "\\\\![a](a.png)",
        "\\\\\\![a](a.png)",
        "a\\![a](a.png)b",
        "![a](a.png) \\![b](b.png) ![c](c.png)",
        "`![a](a.png)`",
        "``![a](a.png)``",
        "`![a](a.png)",
        "![a](a.png)`",
        "``a`![a](a.png)`b``",
        "```\n![a](a.png)\n```",
        "```\n![a](a.png)\n```\n![b](b.jpg)",
        "~~~\n![a](a.png)\n~~~\n![b](b.jpg)",
        "~~~\n![a](a.png)\n```\n![b](b.jpg)\n~~~",
        "```\n![a](a.png)\n~~~\n![b](b.jpg)\n```",
        "````\n![a](a.png)\n```\n![b](b.jpg)\n````",
        "```\n![a](a.png)\n````\n![b](b.jpg)",
        "```\n![a](a.png)",
        "```python\n![a](a.png)\n```",
        "``` `x`\n![a](a.png)\n```",
        "```x`\n![a](a.png)",
        "~~~ x`y\n![a](a.png)\n~~~",
        "   ```\n![a](a.png)\n   ```",
        "    ```\n![a](a.png)\n    ```",
        "```\r\n![a](a.png)\r\n```\r\n![b](b.jpg)",
        "```\n![a](a.png)\n``` x\n![b](b.jpg)",
        "```\n![a](a.png)\n```   \n![b](b.jpg)",
        "```\n![a](a.png)\n  ```\n![b](b.jpg)",
        "```\n![a](a.png)\n    ```\n![b](b.jpg)",
        "text ```inline``` ![a](a.png)",
        "```a```\n![a](a.png)",
        "para one `\n\npara two ` ![a](a.png)",
        "para one `\n \npara two ` ![a](a.png)",
        "para one `\n\t\npara two ` ![a](a.png)",
        "para one `\n\n\npara two ` ![a](a.png)",
        "`a\n![a](a.png)\nb`",
        "``a`![a](a.png)`b``\n\n`![b](b.jpg)`",
        "![a](a.png)\n\n`x\n\n![b](b.jpg)",
        '<img src="a.png">',
        "<img src='a.png'>",
        "<img src=a.png>",
        "<img src=a.png/>",
        "<img src=a.png />",
        '<img src = "a.png" >',
        '<img\nsrc\n=\n"a.png"\n>',
        '<IMG SRC="a.png">',
        "<Img sRc='a.png'>",
        '<img src="a.png" alt="an alt" width="10">',
        '<img alt="an alt" src="a.png">',
        "<img alt='x' src=a.png title=t>",
        '<img src="a.png" src="b.jpg">',
        '<img data-src="b.jpg" src="a.png">',
        '<img data-src="b.jpg">',
        '<img xsrc="b.jpg">',
        '<img x:src="b.jpg">',
        '<img x.src="b.jpg">',
        '<img x-src="b.jpg">',
        '<img _src="b.jpg">',
        '<img alt="src=\'b.jpg\'" src="a.png">',
        "<img alt=\"src='b.jpg'\">",
        '<img srcset="b.jpg 1x" src="a.png">',
        "<img src>",
        "<img src=>",
        '<img src="">',
        '<img src="a.png>',
        "<img src='a.png>",
        "<img src=\"a.png' >",
        "<img>",
        "<img/>",
        "<img >",
        '<imgsrc="a.png">',
        '<img\u00e9 src="a.png">',
        '<img\u0301 src="a.png">',
        '<img_ src="a.png">',
        '<img1 src="a.png">',
        '<img-x src="a.png">',
        '<img.x src="a.png">',
        '<\u0130mg src="a.png">',
        '<\u0131mg src="a.png">',
        '<img s\u017frc="a.png">',
        '<img src="a&amp;b.png">',
        '<img src="a&#46;png">',
        '<img src="a&ampb.png">',
        '<img src="a&notit;.png">',
        '<img src="a&lt;b.png">',
        '<img src="&#x2e;&#x2e;/a.png">',
        '<img src="a.png" alt="a &amp; b &lt;c&gt; &quot;d&quot; &#39;e&#39;">',
        '<img src="a.png" alt="*em* _em_ `code` [link](x) \\ back">',
        '<img src="a.png" alt="line one\nline two\ttab\x07bell">',
        '<img src="a.png" alt="' + "long " * 100 + '">',
        '<img src="a.png" alt="' + "x" * 299 + '">',
        '<img src="a.png" alt="' + "x" * 300 + '">',
        '<img src="a.png" alt="' + "x" * 301 + '">',
        '<img src="a.png" alt="' + "*" * 400 + '">',
        '<img src="a.png" ALT="upper">',
        '<img src="a.png" alt>',
        '<img src="a.png" alt=>',
        '<img src="a.png" alt="">',
        '<img src="a.png" alt=\'single\' alt="double">',
        '<img src="a.png" alt=unquoted>',
        '<img src="a.png" alt="unclosed>',
        '<img src="a.png" title="alt=\'x\'">',
        '<img src="a.png" data-alt="x">',
        '<img src="a.png" /alt="x">',
        '<img src="a.png" alt="x"alt="y">',
        '<img src="a.png" =alt="x">',
        '<img src="a.png" alt=="x">',
        '<img src="a.png"\nalt="x"\n/>',
        'text <img src="a.png"> text <img src="b.jpg"> text',
        '<img src="a.png"><img src="b.jpg">',
        '<img <img src="a.png">',
        '<img src="a.png" <img src="b.jpg">',
        '<img src="a<b.png">',
        '<img src="a>b.png">',
        '\\<img src="a.png">',
        '\\\\<img src="a.png">',
        '`<img src="a.png">`',
        '```\n<img src="a.png">\n```',
        '<img src="' + "a" * 4000 + '.png">',
        "<img " + "x" * 4090 + " src=a.png>",
        "<img " + "x" * 4091 + ">",
        "<img " + "x" * 4092 + ">",
        "<img " + "x" * 4093 + ">",
        '![a](a.png) <img src="a.png">',
        '<img src="a.png"> ![a](a.png)',
        '<img src="a.png" alt="![x](b.jpg)">',
        '![<img src="b.jpg">](a.png)',
        '![a](<img src="b.jpg">)',
        "![a](a.png)" * 3,
        "![a](" + "a" * 2040 + ".png)",
        "![a](" + "a" * 2043 + ".png)",
        "![a](" + "a" * 2044 + ".png)",
        "![a](" + "a" * 2045 + ".png)",
        "![a](" + "a" * 2060 + ".png)",
        "![a](<" + "a" * 2040 + ".png>)",
        "![a](<" + "a" * 2046 + ".png>)",
        "![a](<" + "a" * 2047 + ".png>)",
        "![a](<" + "a" * 2060 + ".png>)",
        '![a](a.png "' + "t" * 296 + '")',
        '![a](a.png "' + "t" * 297 + '")',
        '![a](a.png "' + "t" * 298 + '")',
        '![a](a.png "' + "t" * 299 + '")',
        '![a](a.png "' + "t" * 300 + '")',
        '![a](a.png "' + "t" * 400 + '")',
        "![" + "x" * 296 + "](a.png)",
        "![" + "x" * 297 + "](a.png)",
        "![" + "x" * 298 + "](a.png)",
        "![" + "x" * 299 + "](a.png)",
        "![" + "x" * 300 + "](a.png)",
        "![" + "x" * 400 + "](a.png)",
        "![" + "x" * 297 + "\\](a.png)",
        "![" + "x" * 298 + "\\](a.png)",
        "![" + "x" * 299 + "\\](a.png)",
        "![" + "[" * 100 + "x" + "]" * 100 + "](a.png)",
        "![" + "[" * 100 + "x" + "]" * 99 + "](a.png)",
        "![\u00e9\u4e2d\U0001f600](\u00e9.png)",
        "\U0001f600![a](a.png)\U0001f600",
        '\u4e2d\u6587![a](a.png)\u4e2d\u6587 <img src="b.jpg"> \U0001f600',
        '\r\n![a](a.png)\r\n<img src="b.jpg">\r\n',
        "line\r\n```\r\n![a](a.png)\r\n```\r\n![b](b.jpg)\r\n",
        "![a](a.png)\u2028![b](b.jpg)",
        "![a](a\u00a0b.png)",
        "![a](a\u2003b.png)",
        "![a](a\x01b.png)",
        "![a](a\x7fb.png)",
        "![a](a\tb.png)",
        "![a](a\x0bb.png)",
        "![a](a\x0cb.png)",
        "![a](a\x00b.png)",
    ]
    return prompts
