"""R1062: a local ``<img>`` tag that has been read becomes a Markdown image.

R726 lets an agent show a local picture with a Markdown image or with ``<img src="chart.png">`` (the second
spelling is written down in ``docs/mcp_tools.md`` and ``docs/configuration.md``).  The MCP process reads the file
and used to rewrite only the ``src`` value, so the message that reached the Web UI still held
``<img src="/api/tasks/<id>/images/0">``.  Since R1058 raw HTML is shown as text in all three renderers, so an
agent that wrote ``<img src="chart.png">`` got the *tag* on screen and not the picture.

Now the whole tag is replaced by ``![alt](/api/tasks/<id>/images/0)``.  Only the alt text of the tag survives
(``width``, ``height``, ``title`` and the rest have no place in a message that shows HTML as text).  The label is
made safe: on one line, at most 300 characters, and the characters that could end it early or turn part of it into
emphasis, a code span or a link are escaped.  A tag that is escaped with a backslash is text, as an escaped
Markdown image is, and a tag that is hostile to the scanner (long runs of spaces, quotes, ``=``) is read in one
pass.

Pattern: C + Node runtime (the rewritten message is drawn by the real page and panel code on the real ``marked``
and by the real server renderer, and the picture has to come out of each of them).
"""

from __future__ import annotations

import html
import random
import re
import shutil
import time
from pathlib import Path

import pytest

from ai_intervention_agent import local_images as li
from ai_intervention_agent.web_ui import WebFeedbackUI
from tests.test_local_images_r726 import PNG
from tests.test_raw_html_is_shown_as_text_r1058 import VARIANTS, read
from tests.test_raw_html_is_shown_as_text_r1058 import run as draw_with

TASK = "task-r1062"
URL = li.image_url(TASK, 0)
REPO_ROOT = Path(__file__).resolve().parent.parent


@pytest.fixture(scope="module")
def roots(tmp_path_factory: pytest.TempPathFactory) -> list[Path]:
    folder = tmp_path_factory.mktemp("pictures")
    (folder / "a.png").write_bytes(PNG)
    (folder / "b.png").write_bytes(PNG + b"\x00")
    return li.resolve_allowed_dirs([str(folder)])


def convert(text: str, roots: list[Path]) -> li.PreparedPrompt:
    return li.prepare_prompt_images(text, TASK, roots)


# --------------------------------------------------------------------------------------
# the tag is replaced as a whole

CONVERSIONS = [
    pytest.param('<img src="a.png">', f"![]({URL})", id="bare"),
    pytest.param("<img src='a.png' alt='x'>", f"![x]({URL})", id="single_quotes"),
    pytest.param("<img alt=x src=a.png>", f"![x]({URL})", id="unquoted"),
    pytest.param(
        "<img src=a.png alt=x>",
        f"![x]({URL})",
        id="unquoted_and_last_before_the_bracket",
    ),
    pytest.param(
        '<IMG SRC = "a.png" ALT = "Big &amp; small" />',
        f"![Big & small]({URL})",
        id="upper_case_and_spaced",
    ),
    pytest.param(
        '<img\n  src="a.png"\n  alt="two\n  lines"\n  width="10">',
        f"![two lines]({URL})",
        id="several_lines",
    ),
    pytest.param('<img src="a.png" alt>', f"![]({URL})", id="alt_without_a_value"),
    pytest.param('<img src="a.png" alt="">', f"![]({URL})", id="empty_alt"),
    pytest.param(
        '<img src="a.png" alt="first" alt="second">',
        f"![first]({URL})",
        id="the_first_alt_wins",
    ),
    pytest.param(
        '<img src="a.png" data-alt="no" xalt="no" alt-text="no" alt="yes">',
        f"![yes]({URL})",
        id="only_an_attribute_named_alt_is_alt",
    ),
    pytest.param(
        '<img src="a.png" title="alt=hello" alt="real">',
        f"![real]({URL})",
        id="alt_inside_the_value_of_another_attribute_is_not_alt",
    ),
    pytest.param(
        '<img src="a.png" title="alt=hello">',
        f"![]({URL})",
        id="alt_only_inside_a_value",
    ),
    pytest.param(
        "<img alt='say \"hi\"' src=a.png>",
        f'![say "hi"]({URL})',
        id="one_quote_inside_the_other",
    ),
    pytest.param(
        '<img src="a.png" alt="unterminated>',
        f"![unterminated]({URL})",
        id="a_quote_that_never_closes_ends_with_the_tag",
    ),
    pytest.param(
        '<img src="a.png" alt="x" width="10" height="20" style="border:0" class="c"'
        ' title="t" loading="lazy" onerror="boom()">',
        f"![x]({URL})",
        id="the_other_attributes_are_dropped",
    ),
    pytest.param(
        '<img src="a.png" alt="Big &amp; small &lt;b&gt; &#x4e2d;&#25991;">',
        f"![Big & small <b> 中文]({URL})",
        id="entities_are_decoded",
    ),
]


class TestTheTagIsReplacedAsAWhole:
    @pytest.mark.parametrize(("tag", "expected"), CONVERSIONS)
    def test_the_message_holds_a_markdown_image(
        self, roots: list[Path], tag: str, expected: str
    ) -> None:
        result = convert(tag, roots)
        assert result.prompt == expected
        assert result.images == (li.PromptImage("image/png", PNG),)
        assert result.skipped == ()

    def test_the_text_around_the_tag_stays(self, roots: list[Path]) -> None:
        result = convert('before <img src="a.png" alt="x"> after', roots)
        assert result.prompt == f"before ![x]({URL}) after"

    def test_the_markup_around_the_tag_stays_as_it_was_written(
        self, roots: list[Path]
    ) -> None:
        wrapped = convert('<p align="center"><img src="a.png" alt="chart"></p>', roots)
        assert wrapped.prompt == f'<p align="center">![chart]({URL})</p>'
        linked = convert('[<img src="a.png" alt="go">](https://example.test/)', roots)
        assert linked.prompt == f"[![go]({URL})](https://example.test/)"

    def test_tags_for_one_file_share_one_image(self, roots: list[Path]) -> None:
        result = convert(
            '<img src="a.png" alt="1"> <img src="./a.png" alt="2"> '
            '<img src="b.png" alt="3"> ![4](a.png)',
            roots,
        )
        second = li.image_url(TASK, 1)
        assert result.prompt == f"![1]({URL}) ![2]({URL}) ![3]({second}) ![4]({URL})"
        assert len(result.images) == 2

    def test_an_escaped_tag_is_text_as_an_escaped_image_is(
        self, roots: list[Path]
    ) -> None:
        result = convert(
            '\\<img src="a.png"> and \\\\<img src="a.png" alt="x">',
            roots,
        )
        assert result.prompt == f'\\<img src="a.png"> and \\\\![x]({URL})'
        assert len(result.images) == 1

    def test_a_tag_that_is_not_read_is_not_turned_into_an_image(
        self, roots: list[Path]
    ) -> None:
        missing = convert('<img src="nope.png" alt="gone">', roots)
        assert missing.prompt == "🖼️ (image not shown: file not found) nope.png"
        assert missing.images == ()
        remote = '<img src="https://example.test/a.png" alt="far">'
        assert convert(remote, roots).prompt == remote

    def test_a_tag_in_code_is_left_alone(self, roots: list[Path]) -> None:
        for text in ('`<img src="a.png" alt="x">`', '```\n<img src="a.png">\n```\n'):
            assert convert(text, roots).prompt == text


# --------------------------------------------------------------------------------------
# the label cannot get out of its brackets

LABELS = [
    pytest.param(
        "a [b] `c` *d* _e_ \\ f",
        r"a \[b\] \`c\` \*d\* \_e\_ \\ f",
        id="everything_that_could_end_or_format_the_label",
    ),
    pytest.param(
        "](https://evil.example/x) [x",
        r"\](https://evil.example/x) \[x",
        id="a_label_that_tries_to_become_a_link",
    ),
    pytest.param(
        "ends with a backslash\\",
        "ends with a backslash\\\\",
        id="a_trailing_backslash_cannot_escape_the_bracket",
    ),
    pytest.param(
        "one\n  two\t\tthree\x00four\x1fx",
        "one two three four x",
        id="one_line_without_control_characters",
    ),
    pytest.param("  padded  ", "padded", id="trimmed"),
    pytest.param("中文 图表 *强调*", r"中文 图表 \*强调\*", id="cjk"),
]


def tag_with_alt(alt: str) -> str:
    return f'<img src="a.png" alt="{html.escape(alt)}" width="400">'


class TestTheLabelIsSafe:
    @pytest.mark.parametrize(("alt", "label"), LABELS)
    def test_the_label(self, roots: list[Path], alt: str, label: str) -> None:
        assert convert(tag_with_alt(alt), roots).prompt == f"![{label}]({URL})"

    def test_a_long_alt_is_cut_where_a_markdown_alt_may_end(
        self, roots: list[Path]
    ) -> None:
        limit = li._MAX_ALT_CHARS
        exact = convert(tag_with_alt("x" * limit), roots).prompt
        assert exact == f"![{'x' * limit}]({URL})"
        cut = convert(tag_with_alt("x" * (limit + 100)), roots).prompt
        assert cut == f"![{'x' * (limit - 1)}…]({URL})"

    def test_the_cut_never_splits_an_escape(self, roots: list[Path]) -> None:
        limit = li._MAX_ALT_CHARS
        cut = convert(tag_with_alt("_" * (limit + 100)), roots).prompt
        label = "\\_" * (limit - 1) + "…"
        assert cut == f"![{label}]({URL})"

    def test_whatever_the_tag_holds_the_image_is_well_formed(
        self, roots: list[Path]
    ) -> None:
        label = r"(?:[^\\\[\]`*_\n]|\\[\\\[\]`*_])*"
        shape = re.compile(rf"!\[{label}\]\({re.escape(URL)}\)")
        rng = random.Random(1062)
        pieces = [
            *"\"'=/ \n\t\\[]`*_&;#!()",
            "&amp;", "&lt;", "&#0;", "&#x1f;", "alt", "alt=", "src=", "title=",
            "x", "中", "\x00", "\x1f", " alt='", ' alt="',
        ]  # fmt: skip
        for _ in range(4000):
            junk = "".join(rng.choice(pieces) for _ in range(rng.randint(0, 60)))
            tag = f'<img src="a.png" {junk}>'
            result = convert(tag, roots)
            assert len(result.images) == 1, tag
            assert shape.fullmatch(result.prompt), (tag, result.prompt)


# --------------------------------------------------------------------------------------
# a tag made to be slow to read is read in one pass

HOSTILE_TAGS = {
    "spaces_then_a_stray_quote": '<img src="a.png"' + " " * 4000 + '">',
    "many_attributes": '<img src="a.png" ' + 'a="b" ' * 600 + ">",
    "many_bare_names": '<img src="a.png" ' + "a " * 2000 + ">",
    "equals_signs": '<img src="a.png" ' + "= " * 2000 + ">",
    "an_alt_that_never_closes": '<img src="a.png" alt="' + "x" * 4000 + ">",
    "quotes": '<img src="a.png" ' + "\"'" * 2000 + ">",
    "slashes": '<img src="a.png" ' + "/" * 4000 + ">",
    "backslashes": '<img src="a.png"' + "\\" * 4000 + ">",
}


class TestAHostileTagIsReadInOnePass:
    @pytest.mark.parametrize("name", list(HOSTILE_TAGS))
    def test_one_of_them_takes_no_time(self, roots: list[Path], name: str) -> None:
        # one tag is a fraction of a millisecond; a scan that rereads the tag for every attribute needs seconds
        started = time.perf_counter()
        assert convert(HOSTILE_TAGS[name], roots).prompt
        assert time.perf_counter() - started < 0.5

    def test_two_hundred_and_fifty_six_of_them_take_no_time(
        self, roots: list[Path]
    ) -> None:
        started = time.perf_counter()
        for text in HOSTILE_TAGS.values():
            assert convert(text * li._MAX_REFS_SCANNED, roots).prompt
        assert time.perf_counter() - started < 10


# --------------------------------------------------------------------------------------
# every renderer draws the picture

# what the agent wrote as the alt text -> what the picture says (all the renderers agree on these)
ORDINARY_ALTS = {
    "plain": "chart",
    "brackets": "Q3 [draft] chart",
    "code_marks": "a `code` b",
    "backslash": "back\\slash",
    "trailing_backslash": "end with a backslash\\",
    "emphasis_marks": "*star* _under_",
    "cjk": "中文 图表 *强调*",
    "bracket_and_paren": "](https://evil.example/x) [x",
    "folded_spaces": "a  b\tc",
    "punctuation": "#hash + plus - minus . dot ! bang",
    "parens": "(paren) {brace}",
    "snake_case_url": "https://example.test/x_y_z",
    "quotes": 'say "hi" it\'s',
    "angle_brackets": "a <b>x</b> c",
}
# ``marked`` takes the plain text of a label (CommonMark), so markup that is left in it is flattened there; the
# picture must still be one picture with nothing left over
FLATTENED_ALTS = {
    "strikethrough": "~~x~~",
    "nested_image": "![n](a.png)",
    "nested_link": "[x](https://evil.example/)",
    "autolink": "<user@example.test>",
    "entity_text": "AT&amp;T",
}
# written as a whole message: (message, alt text, visible text, links)
DOCUMENTS = {
    "a_paragraph_of_its_own": (
        'Here is the chart:\n\n<img src="a.png" alt="Q3 [draft] chart" width="400">\n\nDone.',
        "Q3 [draft] chart",
        "Here is the chart: Done.",
        0,
    ),
    "in_a_sentence": (
        'before <img src="a.png" alt="x"> after',
        "x",
        "before after",
        0,
    ),
    "inside_a_link": (
        '[<img src="a.png" alt="go">](https://example.test/)',
        "go",
        "",
        1,
    ),
}


def tag_messages() -> dict[str, str]:
    messages = {name: tag_with_alt(alt) for name, alt in ORDINARY_ALTS.items()}
    messages.update({name: tag_with_alt(alt) for name, alt in FLATTENED_ALTS.items()})
    messages.update({name: text for name, (text, *_) in DOCUMENTS.items()})
    return messages


RENDERERS = [variant.label for variant in VARIANTS] + ["server"]


@pytest.fixture(scope="module")
def drawn(roots: list[Path]) -> dict[str, dict[str, str]]:
    prompts = {
        name: convert(text, roots).prompt for name, text in tag_messages().items()
    }
    server = WebFeedbackUI(prompt="r1062", task_id="r1062", port=19062)
    server.app.config["TESTING"] = True
    server.limiter.enabled = False
    pages: dict[str, dict[str, str]] = {
        "server": {name: server.render_markdown(text) for name, text in prompts.items()}
    }
    if shutil.which("node") is not None:
        for variant in VARIANTS:
            pages[variant.label] = draw_with(variant, texts=prompts)["html"]
    return pages


def images_of(page: str) -> list[dict[str, str | None]]:
    return [attrs for tag, attrs in read(page).elements if tag == "img"]


class TestEveryRendererDrawsThePicture:
    @pytest.mark.parametrize("renderer", RENDERERS)
    @pytest.mark.parametrize("name", [*ORDINARY_ALTS, *FLATTENED_ALTS])
    def test_one_picture_and_nothing_else(
        self, drawn: dict[str, dict[str, str]], renderer: str, name: str
    ) -> None:
        if renderer not in drawn:
            pytest.skip("node runtime unavailable")
        page = drawn[renderer][name]
        found = images_of(page)
        assert len(found) == 1, page
        assert found[0]["src"] == URL, page
        assert read(page).count("a") == 0, page
        assert read(page).text == "", page

    @pytest.mark.parametrize("renderer", RENDERERS)
    @pytest.mark.parametrize("name", list(ORDINARY_ALTS))
    def test_the_picture_says_what_the_tag_said(
        self, drawn: dict[str, dict[str, str]], renderer: str, name: str
    ) -> None:
        if renderer not in drawn:
            pytest.skip("node runtime unavailable")
        page = drawn[renderer][name]
        assert images_of(page)[0]["alt"] == " ".join(ORDINARY_ALTS[name].split()), page

    @pytest.mark.parametrize("renderer", RENDERERS)
    @pytest.mark.parametrize("name", list(DOCUMENTS))
    def test_a_whole_message(
        self, drawn: dict[str, dict[str, str]], renderer: str, name: str
    ) -> None:
        if renderer not in drawn:
            pytest.skip("node runtime unavailable")
        _, alt, visible, links = DOCUMENTS[name]
        page = drawn[renderer][name]
        found = images_of(page)
        assert len(found) == 1, page
        assert found[0]["src"] == URL, page
        assert found[0]["alt"] == alt, page
        assert read(page).count("a") == links, page
        assert read(page).text == visible, page


# --------------------------------------------------------------------------------------
# the documents say what happens


class TestTheDocsSayWhatHappens:
    @pytest.mark.parametrize(
        ("path", "sentence"),
        [
            (
                "docs/configuration.md",
                "shows a Markdown image in its place that keeps only the tag's `alt` text",
            ),
            (
                "docs/configuration.zh-CN.md",
                "随后消息里会用一张 Markdown 图片取代它，只保留标签的 `alt` 文本",
            ),
            (
                "docs/mcp_tools.md",
                "an `<img>` tag is shown as a Markdown image that keeps only its `alt` text",
            ),
            (
                "docs/mcp_tools.zh-CN.md",
                "`<img>` 标签会显示成一张只保留 `alt` 文本的 Markdown 图片",
            ),
            (
                "docs/mcp_tools.md",
                "raw HTML is shown as text, only `<br>` breaks a line",
            ),
            (
                "docs/mcp_tools.zh-CN.md",
                "原始 HTML 按文字显示，只有 `<br>` 会换行",
            ),
        ],
    )
    def test_the_sentence_is_there(self, path: str, sentence: str) -> None:
        text = " ".join((REPO_ROOT / path).read_text(encoding="utf-8").split())
        assert sentence in text
