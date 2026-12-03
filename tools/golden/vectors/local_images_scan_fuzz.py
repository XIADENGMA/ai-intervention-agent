"""Record a seeded fuzz set for the scanner of `local_images.py`.

`local_images_scan.py` records prompts that hit the rules of the scanner one by one. This
recorder adds prompts that nobody chose: sentences built from a grammar, the hand-written
prompts with one small change each, and soups of the characters that the scanner reads.
For each prompt it records the references that `_find_refs` keeps, which depend on the spans of
code as well as on the two scanners, so a wrong span shows too.

The prompts are the same on every run. Every generator takes a seed.

Sets:

- `grammar`: prompts from the grammar of `_local_images_prompts.py`.
- `mutations`: hand-written prompts with a character inserted, removed, replaced or doubled,
  or a slice cut out or repeated.
- `soup`: random runs of the characters and the short words that make up references.

A case is `{"prompt": ..., "out": [[full_start, full_end, dest_start, dest_end, dest, markdown],
...]}`, in characters.
"""

from __future__ import annotations

import random
from typing import Any

from _local_images_prompts import hand_prompts, random_prompt
from _util import isolate_config, write_vectors

isolate_config()

from ai_intervention_agent import local_images as li  # noqa: E402

STRUCTURE = [
    "!",
    "[",
    "]",
    "(",
    ")",
    "<",
    ">",
    '"',
    "'",
    "`",
    "\\",
    "\n",
    "\n\n",
    " ",
    "=",
    "/",
    "&",
    ";",
    "#",
    "~",
    "a",
    "i",
    "\u0130",
    "\u0131",
    "\u017f",
    "\u00e9",
    "\u4e2d",
    "\U0001f600",
    "\u2028",
]

WORDS = [
    "![",
    "](",
    "![a](",
    "](a.png)",
    "<img",
    "<IMG",
    "<img ",
    " src=",
    " SRC=",
    ' src="',
    " src='",
    ' alt="',
    "a.png",
    "b.jpg",
    "```",
    "~~~",
    "``",
    "&amp;",
    "&#46;",
    "&lt;",
    "\\![",
    "\\<img",
    '">',
    "'>",
    " />",
    "<im",
    "<ima",
    "file:///",
    "%20",
    "![a](a.png)",
    "![](b.jpg)",
    "![a](<a b.png>)",
    '<img src="a.png">',
    "<img src=b.jpg alt=x>",
    "`x`",
    "\n```\n",
]


def row(ref: Any) -> list[Any]:
    return [
        ref.full_start,
        ref.full_end,
        ref.dest_start,
        ref.dest_end,
        ref.dest,
        ref.markdown,
    ]


def mutate(rng: random.Random, text: str) -> str:
    if not text:
        return rng.choice(STRUCTURE)
    at = rng.randrange(len(text))
    kind = rng.randrange(6)
    if kind == 0:
        return text[:at] + rng.choice(STRUCTURE) + text[at:]
    if kind == 1:
        return text[:at] + text[at + 1 :]
    if kind == 2:
        return text[:at] + rng.choice(STRUCTURE) + text[at + 1 :]
    if kind == 3:
        return text[:at] + text[at] + text[at:]
    end = min(len(text), at + rng.randint(1, 12))
    if kind == 4:
        return text[:at] + text[end:]
    return text[:end] + text[at:end] + text[end:]


def grammar_prompts() -> list[str]:
    rng = random.Random(31)
    return [random_prompt(rng, rng.randint(1, 14)) for _ in range(3400)]


def mutated_prompts() -> list[str]:
    rng = random.Random(32)
    out = []
    for prompt in hand_prompts():
        text = prompt.replace("{tree}", "/work/tree")
        if len(text) > 400:
            continue
        for _ in range(6):
            mutated = text
            for _ in range(rng.randint(1, 2)):
                mutated = mutate(rng, mutated)
            out.append(mutated)
    return out


def soup_prompts() -> list[str]:
    rng = random.Random(33)
    out = []
    for _ in range(4000):
        parts = []
        for _ in range(rng.randint(1, 24)):
            parts.append(
                rng.choice(WORDS) if rng.random() < 0.5 else rng.choice(STRUCTURE)
            )
        out.append("".join(parts))
    return out


def record(prompts: list[str]) -> list[dict[str, Any]]:
    seen: set[str] = set()
    cases = []
    for prompt in prompts:
        if prompt in seen:
            continue
        seen.add(prompt)
        cases.append({"prompt": prompt, "out": [row(r) for r in li._find_refs(prompt)]})
    return cases


def main() -> None:
    data = {
        "grammar": record(grammar_prompts()),
        "mutations": record(mutated_prompts()),
        "soup": record(soup_prompts()),
    }
    write_vectors("local_images_scan_fuzz", data)


if __name__ == "__main__":
    main()
