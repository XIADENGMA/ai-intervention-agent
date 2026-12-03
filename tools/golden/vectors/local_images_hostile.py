"""Record `prepare_prompt_images` on prompts that are made to be slow to scan.

The agent writes the prompt and may send megabytes of it. The Python tests
`test_scanning_is_linear_on_hostile_input`, `TestAHostileTagIsReadInOnePass` and
`TestTheCostStaysSmall` time the scan and check little else. The Rust port is timed by
`tests/local_images_hostile.rs`. This file records what Python answers to each of those prompts,
as a digest, so that a quick scan cannot be a wrong one.

Sets:

- `tree`: the files that the prompts name (`a.png` and `shot.png`), as in `_local_images_tree.py`.
- `prompts`: a case is a name, the prompt as `parts` (`[piece, count]`, the prompt is every piece
  repeated `count` times) and `out`: the length and the SHA-256 of the prompt that Python builds,
  the images as `[mime_type, size, sha256]`, and the references that were skipped by reason.

Every case runs under two roots of different lengths, and the recorder stops if the results
differ, because the Rust test runs under a root of its own.
"""

from __future__ import annotations

import base64
import hashlib
from collections import Counter
from pathlib import Path
from typing import Any

from _local_images_tree import tree
from _util import isolate_config, write_vectors

isolate_config()

from ai_intervention_agent import local_images as li  # noqa: E402

TASK = "proj-1234"

PNG = bytes.fromhex(
    "89504e470d0a1a0a0000000d49484452000000010000000108060000001f15c489"
    "0000000d4944415478da63f8cfc0f01f0005000201a1b0d1d40000000049454e44ae426082"
)
TREE: dict[str, Any] = {
    "files": {
        "a.png": [base64.b64encode(PNG).decode()],
        "shot.png": [base64.b64encode(PNG).decode()],
    }
}

Parts = list[tuple[str, int]]


def growing_runs(size: int) -> Parts:
    """Runs of 1, 2, 3 ... backticks, each followed by a space. No run has a partner."""
    parts: Parts = []
    total = 0
    length = 1
    while total < size:
        parts.append(("`" * length + " ", 1))
        total += length + 1
        length += 1
    return parts


# `test_scanning_is_linear_on_hostile_input`
HOSTILE: dict[str, Parts] = {
    "bang_brackets": [("![", 400_000)],
    "open_images": [("![a](", 150_000)],
    "open_brackets": [("![", 1), ("[", 300_000)],
    "bare_img_tags": [("<img ", 150_000)],
    "backticks": [("`", 400_000)],
    "runs_of_one_to_forty": [("`" * (n % 40 + 1) + "x", 1) for n in range(40_000)],
    "open_parens": [("![a](", 1), ("(", 300_000)],
    "backslashes_in_angle_brackets": [("![a](<", 1), ("\\", 300_000)],
    "fences": [("```\n", 200_000)],
    "escaped_bangs": [("\\![", 200_000)],
}

# `HOSTILE_TAGS` of `test_html_image_becomes_a_markdown_image_r1062.py`
TAGS: dict[str, Parts] = {
    "spaces_then_a_stray_quote": [('<img src="a.png"', 1), (" ", 4000), ('">', 1)],
    "many_attributes": [('<img src="a.png" ', 1), ('a="b" ', 600), (">", 1)],
    "many_bare_names": [('<img src="a.png" ', 1), ("a ", 2000), (">", 1)],
    "equals_signs": [('<img src="a.png" ', 1), ("= ", 2000), (">", 1)],
    "an_alt_that_never_closes": [('<img src="a.png" alt="', 1), ("x", 4000), (">", 1)],
    "quotes": [('<img src="a.png" ', 1), ("\"'", 2000), (">", 1)],
    "slashes": [('<img src="a.png" ', 1), ("/", 4000), (">", 1)],
    "backslashes": [('<img src="a.png"', 1), ("\\", 4000), (">", 1)],
}


def text_of(parts: Parts) -> str:
    return "".join(piece * count for piece, count in parts)


def cases() -> list[tuple[str, Parts]]:
    out: list[tuple[str, Parts]] = list(HOSTILE.items())
    for name, parts in TAGS.items():
        out.append((f"tag_{name}", parts))
        # the tag again and again, up to the number of references that the scanner looks at
        out.append(
            (
                f"tag_{name}_x{li._MAX_REFS_SCANNED}",
                [(text_of(parts), li._MAX_REFS_SCANNED)],
            )
        )
    # `TestTheCostStaysSmall`: the image behind a paragraph of runs that have no partner
    out.append(
        (
            "an_image_behind_runs_of_every_length",
            [*growing_runs(600_000), ("![shot](shot.png)", 1)],
        )
    )
    return out


def answer(prompt: str, root: Path) -> dict[str, Any]:
    prepared = li.prepare_prompt_images(prompt, TASK, [root])
    return {
        "prompt_chars": len(prepared.prompt),
        "prompt_sha256": hashlib.sha256(prepared.prompt.encode("utf-8")).hexdigest(),
        "images": [
            [image.mime_type, len(image.data), hashlib.sha256(image.data).hexdigest()]
            for image in prepared.images
        ],
        "skipped": dict(
            sorted(Counter(item.reason.name for item in prepared.skipped).items())
        ),
    }


def main() -> None:
    recorded = []
    with tree(TREE) as short, tree(TREE, extra_depth=30) as long:
        for name, parts in cases():
            prompt = text_of(parts)
            first, second = answer(prompt, short), answer(prompt, long)
            if first != second:
                raise SystemExit(
                    f"the root changes the result of {name}:\n{first}\n{second}"
                )
            recorded.append({"name": name, "parts": parts, "out": first})
    write_vectors("local_images_hostile", {"tree": TREE, "prompts": recorded})


if __name__ == "__main__":
    main()
