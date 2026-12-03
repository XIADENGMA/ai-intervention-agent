"""Record the messages of `test_html_image_becomes_a_markdown_image_r1062.py` for the Rust port.

An `<img>` tag in a prompt becomes a Markdown image after the file is read. The Python test file
checks the text that comes out for a few dozen tags, for alt texts that must not get out of their
brackets, for 4000 seeded tags with junk in them, and for messages that the Web UI renderers
draw. The renderers are JavaScript that the Web UI serves unchanged, so what the port owes them
is the same Markdown text. This recorder runs those messages through Python and writes the
answers, and `tests/vectors_local_images_tags.rs` replays them.

Sets:

- `tree`: the files that the messages name (`a.png` and `b.png`), as in `_local_images_tree.py`.
- `prompts`: a case is a `group` (`conversions`, `around`, `not_read`, `labels`, `cuts`,
  `renderers`, `junk`), a name, a prompt and `out`: the prompt that Python builds, the images as
  `[mime_type, size, sha256]` and the references that were skipped with the name of the reason.

Every case runs under two roots of different lengths, and the recorder stops if the results
differ, because the Rust test runs under a root of its own.
"""

from __future__ import annotations

import base64
import hashlib
import html
import random
from pathlib import Path
from typing import Any

from _local_images_tree import tree
from _util import isolate_config, write_vectors

isolate_config()

from ai_intervention_agent import local_images as li  # noqa: E402

TASK = "task-r1062"

PNG = bytes.fromhex(
    "89504e470d0a1a0a0000000d49484452000000010000000108060000001f15c489"
    "0000000d4944415478da63f8cfc0f01f0005000201a1b0d1d40000000049454e44ae426082"
)


def spec(data: bytes) -> list[str]:
    return [base64.b64encode(data).decode()]


TREE: dict[str, Any] = {
    "files": {"a.png": spec(PNG), "b.png": spec(PNG + b"\x00")},
}

# `CONVERSIONS`
CONVERSIONS: dict[str, str] = {
    "bare": '<img src="a.png">',
    "single_quotes": "<img src='a.png' alt='x'>",
    "unquoted": "<img alt=x src=a.png>",
    "unquoted_and_last_before_the_bracket": "<img src=a.png alt=x>",
    "upper_case_and_spaced": '<IMG SRC = "a.png" ALT = "Big &amp; small" />',
    "several_lines": '<img\n  src="a.png"\n  alt="two\n  lines"\n  width="10">',
    "alt_without_a_value": '<img src="a.png" alt>',
    "empty_alt": '<img src="a.png" alt="">',
    "the_first_alt_wins": '<img src="a.png" alt="first" alt="second">',
    "only_an_attribute_named_alt_is_alt": (
        '<img src="a.png" data-alt="no" xalt="no" alt-text="no" alt="yes">'
    ),
    "alt_inside_the_value_of_another_attribute_is_not_alt": (
        '<img src="a.png" title="alt=hello" alt="real">'
    ),
    "alt_only_inside_a_value": '<img src="a.png" title="alt=hello">',
    "one_quote_inside_the_other": "<img alt='say \"hi\"' src=a.png>",
    "a_quote_that_never_closes_ends_with_the_tag": '<img src="a.png" alt="unterminated>',
    "the_other_attributes_are_dropped": (
        '<img src="a.png" alt="x" width="10" height="20" style="border:0" class="c"'
        ' title="t" loading="lazy" onerror="boom()">'
    ),
    "entities_are_decoded": (
        '<img src="a.png" alt="Big &amp; small &lt;b&gt; &#x4e2d;&#25991;">'
    ),
}

# the messages of the other tests of `TestTheTagIsReplacedAsAWhole`
AROUND: dict[str, str] = {
    "the_text_around_the_tag_stays": 'before <img src="a.png" alt="x"> after',
    "the_markup_around_the_tag_stays": '<p align="center"><img src="a.png" alt="chart"></p>',
    "inside_a_link": '[<img src="a.png" alt="go">](https://example.test/)',
    "tags_for_one_file_share_one_image": (
        '<img src="a.png" alt="1"> <img src="./a.png" alt="2"> '
        '<img src="b.png" alt="3"> ![4](a.png)'
    ),
    "an_escaped_tag_is_text": '\\<img src="a.png"> and \\\\<img src="a.png" alt="x">',
}

NOT_READ: dict[str, str] = {
    "missing": '<img src="nope.png" alt="gone">',
    "remote": '<img src="https://example.test/a.png" alt="far">',
    "in_inline_code": '`<img src="a.png" alt="x">`',
    "in_a_fence": '```\n<img src="a.png">\n```\n',
}

# `LABELS`: the alt texts that must not get out of their brackets
LABELS: dict[str, str] = {
    "everything_that_could_end_or_format_the_label": "a [b] `c` *d* _e_ \\ f",
    "a_label_that_tries_to_become_a_link": "](https://evil.example/x) [x",
    "a_trailing_backslash_cannot_escape_the_bracket": "ends with a backslash\\",
    "one_line_without_control_characters": "one\n  two\t\tthree\x00four\x1fx",
    "trimmed": "  padded  ",
    "cjk": "中文 图表 *强调*",
}

# the renderer tests: what the agent wrote as the alt text
ORDINARY_ALTS: dict[str, str] = {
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
FLATTENED_ALTS: dict[str, str] = {
    "strikethrough": "~~x~~",
    "nested_image": "![n](a.png)",
    "nested_link": "[x](https://evil.example/)",
    "autolink": "<user@example.test>",
    "entity_text": "AT&amp;T",
}
DOCUMENTS: dict[str, str] = {
    "a_paragraph_of_its_own": (
        'Here is the chart:\n\n<img src="a.png" alt="Q3 [draft] chart" width="400">\n\nDone.'
    ),
    "in_a_sentence": 'before <img src="a.png" alt="x"> after',
    "inside_a_link": '[<img src="a.png" alt="go">](https://example.test/)',
}


def tag_with_alt(alt: str) -> str:
    return f'<img src="a.png" alt="{html.escape(alt)}" width="400">'


def junk_tags() -> dict[str, str]:
    """The 4000 tags of `test_whatever_the_tag_holds_the_image_is_well_formed`."""
    rng = random.Random(1062)
    pieces = [
        *"\"'=/ \n\t\\[]`*_&;#!()",
        "&amp;", "&lt;", "&#0;", "&#x1f;", "alt", "alt=", "src=", "title=",
        "x", "中", "\x00", "\x1f", " alt='", ' alt="',
    ]  # fmt: skip
    out = {}
    for number in range(4000):
        junk = "".join(rng.choice(pieces) for _ in range(rng.randint(0, 60)))
        out[f"junk_{number}"] = f'<img src="a.png" {junk}>'
    return out


def cases() -> list[tuple[str, str, str]]:
    limit = li._MAX_ALT_CHARS
    groups: list[tuple[str, dict[str, str]]] = [
        ("conversions", CONVERSIONS),
        ("around", AROUND),
        ("not_read", NOT_READ),
        ("labels", {name: tag_with_alt(alt) for name, alt in LABELS.items()}),
        (
            "cuts",
            {
                "exactly_the_limit": tag_with_alt("x" * limit),
                "past_the_limit": tag_with_alt("x" * (limit + 100)),
                "escapes_are_not_split": tag_with_alt("_" * (limit + 100)),
            },
        ),
        (
            "renderers",
            {
                **{
                    f"ordinary_{n}": tag_with_alt(alt)
                    for n, alt in ORDINARY_ALTS.items()
                },
                **{
                    f"flattened_{n}": tag_with_alt(alt)
                    for n, alt in FLATTENED_ALTS.items()
                },
                **{f"document_{n}": text for n, text in DOCUMENTS.items()},
            },
        ),
        ("junk", junk_tags()),
    ]
    return [
        (group, name, prompt)
        for group, members in groups
        for name, prompt in members.items()
    ]


def answer(prompt: str, root: Path) -> dict[str, Any]:
    prepared = li.prepare_prompt_images(prompt, TASK, [root])
    return {
        "prompt": prepared.prompt,
        "images": [
            [image.mime_type, len(image.data), hashlib.sha256(image.data).hexdigest()]
            for image in prepared.images
        ],
        "skipped": [[item.ref, item.reason.name] for item in prepared.skipped],
    }


def main() -> None:
    recorded = []
    with tree(TREE) as short, tree(TREE, extra_depth=30) as long:
        for group, name, prompt in cases():
            first, second = answer(prompt, short), answer(prompt, long)
            if first != second:
                raise SystemExit(
                    f"the root changes the result of {name}:\n{first}\n{second}"
                )
            recorded.append(
                {"group": group, "name": name, "prompt": prompt, "out": first}
            )
    write_vectors("local_images_tags", {"tree": TREE, "prompts": recorded})


if __name__ == "__main__":
    main()
