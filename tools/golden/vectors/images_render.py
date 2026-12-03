"""Record what the renderers of the Web UI draw for the Markdown image that an `<img>` tag became,
from `tests/test_html_image_becomes_a_markdown_image_r1062.py`.

The Python file runs the prompt that `prepare_prompt_images` builds through five renderers: the
four scripts of the page (`app.js`, `multi_task.js` and their minified copies) and the panel of
the VS Code extension. It checks that each draws one picture with the address of the image, the
label as its alt text, and nothing else: no link and no text, except in the three whole messages.
The scripts of the page go away with the port, and the page draws with `aiia-ui-render` instead.
This recorder keeps what the five drew, so that `crates/aiia-ui-render/tests/vectors_images_render.rs`
can hold the new renderer to the same drawing.

A message is one of the 22 of the Python file: 14 alt texts that all renderers keep as written
(after white space is folded), 5 whose markup the renderers flatten, and 3 whole messages. The
recorder reads the messages and what is expected of them from the test file, runs the five
renderers as the test does, and stops if one of them draws something that the test would refuse.
It also stops if the five differ from each other, because the replay holds one answer.

The vector has:

- `messages`: for each message its `name`, `kind`, the `tag` text that the agent wrote, the
  `prompt` that Python builds from it, what is `expect`ed and what was `drawn`: the pictures as
  `{src, alt}`, the number of links, and the visible text, read as the test reads them.
- `renderers`: the labels of the five renderers that agreed.
- `url`: the address of the image.
"""

from __future__ import annotations

import shutil
import sys
import tempfile
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).parent))

from _util import REPO, isolate_config, write_vectors

isolate_config()
sys.path.insert(0, str(REPO))

from ai_intervention_agent import local_images as li  # noqa: E402
from tests import test_html_image_becomes_a_markdown_image_r1062 as r1062  # noqa: E402
from tests.test_raw_html_is_shown_as_text_r1058 import (  # noqa: E402
    VARIANTS,
    read,
)
from tests.test_raw_html_is_shown_as_text_r1058 import run as draw_with  # noqa: E402

PNG = bytes.fromhex(
    "89504e470d0a1a0a0000000d49484452000000010000000108060000001f15c489"
    "0000000d4944415478da63f8cfc0f01f0005000201a1b0d1d40000000049454e44ae426082"
)


def expectations() -> dict[str, dict[str, Any]]:
    """What the test asserts of each message, by name."""
    expected: dict[str, dict[str, Any]] = {}
    for name, alt in r1062.ORDINARY_ALTS.items():
        expected[name] = {
            "kind": "ordinary",
            "alt": " ".join(alt.split()),
            "links": 0,
            "text": "",
        }
    for name in r1062.FLATTENED_ALTS:
        expected[name] = {"kind": "flattened", "alt": None, "links": 0, "text": ""}
    for name, (_, alt, visible, links) in r1062.DOCUMENTS.items():
        expected[name] = {
            "kind": "document",
            "alt": alt,
            "links": links,
            "text": visible,
        }
    return expected


def observed(page: str) -> dict[str, Any]:
    """What the test reads from a page: the pictures, the links and the visible text."""
    dom = read(page)
    return {
        "images": [
            {"src": attrs.get("src"), "alt": attrs.get("alt")}
            for tag, attrs in dom.elements
            if tag == "img"
        ],
        "links": dom.count("a"),
        "text": dom.text,
    }


def refuse_if_the_test_would(
    name: str, expect: dict[str, Any], seen: dict[str, Any]
) -> None:
    """The assertions of `TestEveryRendererDrawsThePicture`."""
    images = seen["images"]
    assert len(images) == 1, (name, seen)
    assert images[0]["src"] == r1062.URL, (name, seen)
    if expect["alt"] is not None:
        assert images[0]["alt"] == expect["alt"], (name, seen)
    assert seen["links"] == expect["links"], (name, seen)
    assert seen["text"] == expect["text"], (name, seen)


def main() -> None:
    assert shutil.which("node") is not None, "the renderers run in node"
    expected = expectations()
    messages = r1062.tag_messages()
    assert sorted(messages) == sorted(expected)
    with tempfile.TemporaryDirectory() as raw:
        folder = Path(raw).resolve() / "pictures"
        folder.mkdir()
        (folder / "a.png").write_bytes(PNG)
        (folder / "b.png").write_bytes(PNG + b"\x00")
        roots = li.resolve_allowed_dirs([str(folder)])
        prompts = {
            name: li.prepare_prompt_images(text, r1062.TASK, roots).prompt
            for name, text in messages.items()
        }
    pages = {
        variant.label: draw_with(variant, texts=prompts)["html"] for variant in VARIANTS
    }
    recorded = []
    for name, tag in messages.items():
        drawn_by = {label: observed(html[name]) for label, html in pages.items()}
        for label, seen in drawn_by.items():
            refuse_if_the_test_would(f"{label}: {name}", expected[name], seen)
        first = next(iter(drawn_by.values()))
        assert all(seen == first for seen in drawn_by.values()), (name, drawn_by)
        recorded.append(
            {
                "name": name,
                "kind": expected[name]["kind"],
                "tag": tag,
                "prompt": prompts[name],
                "expect": {k: expected[name][k] for k in ("alt", "links", "text")},
                "drawn": first,
            }
        )
    data = {
        "recorded_by": "tools/golden/vectors/images_render.py",
        "from_tests": "tests/test_html_image_becomes_a_markdown_image_r1062.py",
        "url": r1062.URL,
        "renderers": [variant.label for variant in VARIANTS],
        "messages": recorded,
    }
    path = write_vectors("images_render", data)
    print(f"wrote {path}: {len(recorded)} messages", file=sys.stderr)


if __name__ == "__main__":
    main()
