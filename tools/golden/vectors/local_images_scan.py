"""Record what the scanner of `local_images.py` finds in a prompt.

The scanner reads Markdown images and `<img>` tags out of text that an agent wrote. It skips
fenced code and inline code, cuts every part at a limit, and builds the text that replaces a
reference. The Rust port has no regex for it, so every step is checked against Python here.
`local_images_scan_fuzz.py` adds a large seeded set of prompts. `local_images_files.py` records
what is done with the files that the references name.

Sets:

- `code_ranges`: the half-open spans of code in a prompt.
- `find_refs`: the references that the scanner keeps, as
  `[full_start, full_end, dest_start, dest_end, dest, markdown]`, in characters.
- `html_attribute`: the decoded value of an attribute of an `<img>` tag.
- `markdown_image`: the Markdown image that stands in for an `<img>` tag.
- `placeholder`: the text that stands in for a reference that cannot be used.
- `spellings`, `local_spellings`: the path spellings of a destination.

The prompts include some around the number of references that the scanner looks at, and some
that make a scanner loop. A prompt that names a file uses `/work/tree` for the folder, which is
only text here.
"""

from __future__ import annotations

import random
from typing import Any

from _local_images_prompts import (
    ALTS,
    ATTRIBUTE_NAMES,
    DESTINATIONS,
    HTML_VALUES,
    hand_prompts,
    html_tag,
    random_prompt,
)
from _util import isolate_config, tricky_strings, write_vectors

isolate_config()

from ai_intervention_agent import local_images as li  # noqa: E402

TREE = "/work/tree"


def ref_row(ref: Any) -> list[Any]:
    return [
        ref.full_start,
        ref.full_end,
        ref.dest_start,
        ref.dest_end,
        ref.dest,
        ref.markdown,
    ]


def prompts() -> list[str]:
    out = [prompt.replace("{tree}", TREE) for prompt in hand_prompts()]
    rng = random.Random(21)
    for _ in range(1500):
        out.append(random_prompt(rng, rng.randint(1, 8)))
    out.extend(limit_prompts())
    out.extend(long_prompts())
    return out


def limit_prompts() -> list[str]:
    """Prompts around `_MAX_REFS_SCANNED`, with code, escapes and both syntaxes mixed in."""
    md = "![a](a.png) "
    tag = '<img src="a.png"> '
    prompts = []
    for count in (1, 255, 256, 257, 300):
        prompts.append(md * count)
        prompts.append(tag * count)
    prompts.append(md * 200 + tag * 200)
    prompts.append(tag * 200 + md * 200)
    prompts.append((md + tag) * 150)
    prompts.append("`![a](b.png)` " * 300 + "![a](c.png)")
    prompts.append("\\![a](b.png) " * 300 + "![a](c.png)")
    prompts.append("![x" * 300 + "![a](c.png)")
    prompts.append("![](" * 300 + "![a](c.png)")
    prompts.append("<img " * 300 + '<img src="c.png">')
    prompts.append("<img src=a.png" * 300)
    prompts.append("```\n" + md * 300 + "```\n" + md * 3)
    prompts.append(md * 255 + "```\n" + md * 3 + "```\n" + md * 3)
    prompts.append("\\" + tag * 300 + tag)
    prompts.append("`" + md * 300 + "`" + md)
    return prompts


def long_prompts() -> list[str]:
    """Texts of a few thousand characters that make a scanner loop or scan again."""
    return [
        "`" * 3000,
        "`a" * 2000,
        "`" + "``" + "```" + "````" * 100,
        "".join("`" * n + "x" for n in range(1, 80)),
        "".join("`" * n + "x" for n in range(79, 0, -1)),
        "``a`" * 800 + "![a](b.png)",
        "\n\n".join("`" * (n % 5 + 1) + "![a](b.png)" for n in range(200)),
        "```\n" * 400,
        "~~~\n```\n" * 300,
        ("```\n![a](b.png)\n```\n") * 100,
        "![" * 1000 + "](a.png)" * 3,
        "![a](" + "(" * 500 + "a.png" + ")" * 500 + ")",
        "![a](" + "\\(" * 600 + ")",
        "<img " + "a=b " * 1000 + "src=c.png>",
        "<img " + 'a="b" ' * 600 + 'src="c.png">',
        "<img " + "<" * 3 + "src=a.png>",
        ("<img src=a.png>" + "x" * 4000) * 3,
        "<img" + " " * 4000 + "src=a.png>",
        "<img" + " " * 4095 + ">",
        "<img" + " " * 4096 + ">",
        "<img" + " " * 4097 + ">",
        "<img src=a.png" + "x" * 5000,
        '<img src="' + "a" * 5000 + '">',
        "&" * 3000,
        "&#" * 1500,
        "&amp" * 1000,
        "![a](&amp;)" * 20,
    ]


def record_code_ranges(texts: list[str]) -> list[dict[str, Any]]:
    return [
        {"text": text, "out": [list(span) for span in li._code_ranges(text)]}
        for text in texts
    ]


def record_find_refs(texts: list[str]) -> list[dict[str, Any]]:
    return [
        {"prompt": text, "out": [ref_row(ref) for ref in li._find_refs(text)]}
        for text in texts
    ]


# --- the tag helpers ---------------------------------------------------------------------------


def tags() -> list[str]:
    """`<img>` tags: the ones that the scanner reads out of the prompts, and made-up ones."""
    out: list[str] = []
    for text in prompts():
        for match in li._IMG_TAG_RE.finditer(text):
            out.append(match.group(0))
    rng = random.Random(22)
    for _ in range(600):
        out.append(html_tag(rng))
    for name in ATTRIBUTE_NAMES:
        for value in HTML_VALUES[:6]:
            out.append(f'<img {name}="{value}">')
            out.append(f"<img {name}={value}>")
            out.append(f"<img {name}='{value}' alt=x>")
    for alt in ALTS:
        out.append(f'<img src="a.png" alt="{alt}">')
        out.append(f"<img src='a.png' alt='{alt}'>")
    out.extend(
        [
            "",
            "<img",
            "<img>",
            "<im",
            "<img \u212a=x>",
            '<img \u212a="x" k="y">',
            '<img K="x">',
            '<img \u0130="x">',
            "<img \u03a3=x>",
            '<img alt="a\u2028b\u0085c\u00a0d">',
            '<img alt="  many   spaces\t\tand\nlines  ">',
            '<img alt="' + "\u00e9" * 400 + '">',
            '<img alt="' + "&amp;" * 200 + '">',
            '<img alt="&#0;&#x7f;&#128;">',
            '<img alt="\x00\x1f\x7f">',
        ]
    )
    seen: set[str] = set()
    unique = []
    for tag in out:
        if tag not in seen:
            seen.add(tag)
            unique.append(tag)
    return unique


WANTED = ["alt", "src", "title", "k", "width", "data-src"]


def record_html_attribute(all_tags: list[str]) -> list[dict[str, Any]]:
    cases = []
    for number, tag in enumerate(all_tags):
        for wanted in WANTED:
            if number % 3 and wanted not in ("alt", "src"):
                continue
            cases.append(
                {
                    "tag": tag,
                    "wanted": wanted,
                    "out": li._html_attribute(tag, wanted),
                }
            )
    return cases


def record_markdown_image(all_tags: list[str]) -> list[dict[str, Any]]:
    cases = []
    for number, tag in enumerate(all_tags):
        url = li.image_url("task-1", number % 8)
        cases.append({"tag": tag, "url": url, "out": li._markdown_image(tag, url)})
    return cases


# --- placeholders ------------------------------------------------------------------------------


def record_placeholder() -> list[dict[str, Any]]:
    dests = [
        *DESTINATIONS,
        "a`b.png",
        "a|b.png",
        "a\nb.png",
        "a\tb.png\r",
        "\x00\x1f\x7f.png",
        "  padded.png  ",
        "\n\ttrimmed\n",
        "a<b>&\"'.png",
        "&amp;&lt;",
        "x" * 119,
        "x" * 120,
        "x" * 121,
        "x" * 500,
        "\u00e9" * 121,
        "\U0001f600" * 130,
        "`" * 130,
        " " * 10 + "x" * 130,
        "\u2028\u00a0\u3000",
        "\u0085x\u0085",
        *tricky_strings(23, 80),
    ]
    cases = []
    for dest in dests:
        for markdown in (True, False):
            for reason in li.Reason:
                if markdown and reason not in (
                    li.Reason.NOT_FOUND,
                    li.Reason.OUTSIDE,
                ):
                    continue
                if not markdown and reason is li.Reason.UNREADABLE:
                    continue
                ref = li._Ref(0, 0, 0, 0, dest, markdown)
                cases.append(
                    {
                        "dest": dest,
                        "markdown": markdown,
                        "reason": reason.name,
                        "out": li._placeholder(ref, reason),
                    }
                )
    return cases


# --- spellings ---------------------------------------------------------------------------------


def spelling_inputs() -> list[str]:
    out = [
        *DESTINATIONS,
        "a#b",
        "#",
        "?",
        "a?b",
        "a?b#c",
        "a#b?c",
        "a%23b#c",
        "a%3Fb?c",
        "%23",
        "a%2523b",
        "a%25",
        "%",
        "%zz",
        "%C3%A9.png",
        "%FF.png",
        "a.png?x=%20",
        "  a.png  ",
        "\ta.png\n",
        "file:///a%20b.png",
        "file:///a.png#frag",
        "file:///a.png?x=1",
        "file://localhost/a.png",
        "file://LOCALHOST/a.png",
        "file://host/a.png",
        "file:/a.png",
        "file:a.png",
        "file:",
        "file:///",
        "file:////a.png",
        "file:///a%00b.png",
        "file:///a%2Fb.png",
        "file:///%E4%B8%AD.png",
        "file:///C:/dir/a.png",
        "file://[::1]/a.png",
        "file://localhost:80/a.png",
        "file://user@localhost/a.png",
        "Fi\u212ale:///a.png",
        "\u017file:///a.png",
        "fi\u0130le:///a.png",
        "C:\\a.png",
        "C:/a.png",
        "C:",
        "c:",
        "1:/a.png",
        "\u00e9:/a.png",
        "ab:/a.png",
        "a+b:c",
        "a.b:c",
        "a-b:c",
        "-a:b",
        "http:",
        "HTTP:x",
        "https://a/b.png",
        "ftp://a/b.png",
        "mailto:x",
        "//a/b.png",
        "///a/b.png",
        "\\\\a\\b.png",
        "~/a.png",
        "~\\a.png",
        "~a/b.png",
        "~",
        "./a.png",
        "../a.png",
        "a/../b.png",
        "a//b.png",
        "/a//b/./c.png",
    ]
    out.extend(tricky_strings(24, 120, 12))
    out.extend(f"a{piece}b" for piece in ("%00", "%2f", "%5c", "\x00", "\\", "%"))
    return out


def record_spellings() -> list[dict[str, Any]]:
    return [{"text": text, "out": li._spellings(text)} for text in spelling_inputs()]


def record_local_spellings() -> list[dict[str, Any]]:
    return [
        {"dest": dest, "out": li._local_spellings(dest)} for dest in spelling_inputs()
    ]


def main() -> None:
    texts = prompts()
    all_tags = tags()
    data = {
        "code_ranges": record_code_ranges(texts),
        "find_refs": record_find_refs(texts),
        "html_attribute": record_html_attribute(all_tags),
        "markdown_image": record_markdown_image(all_tags),
        "placeholder": record_placeholder(),
        "spellings": record_spellings(),
        "local_spellings": record_local_spellings(),
    }
    write_vectors("local_images_scan", data)


if __name__ == "__main__":
    main()
