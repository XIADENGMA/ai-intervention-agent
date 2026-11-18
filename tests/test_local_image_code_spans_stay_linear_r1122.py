"""The code-span scan of the local-image reader grows with the text, not with its square.

The AI agent writes the prompt and may send a megabyte of it. The reader has to know which parts are
code, because an image inside code is only text. The first version went back to the end of the paragraph
for every run of backticks that had no partner. A paragraph made of runs of 1, 2, 3 ... backticks took
13 seconds at 850 KB. These tests pin two things: the spans are the ones the simple scan finds, and the
cost stays small on that kind of paragraph.
"""

from __future__ import annotations

import random
import time
from collections.abc import Callable
from itertools import product
from pathlib import Path

import pytest

from ai_intervention_agent import local_images as li

PNG = bytes.fromhex(
    "89504e470d0a1a0a0000000d49484452000000010000000108060000001f15c489"
    "0000000d4944415478da63f8cfc0f01f0005000201a1b0d1d40000000049454e44ae426082"
)
TASK = "proj-1234"


def simple_scan(paragraph: str, offset: int) -> list[tuple[int, int]]:
    """Reference: for every opener, look at every later run until one has the same length."""
    spans: list[tuple[int, int]] = []
    length = len(paragraph)
    index = 0
    while True:
        opener = paragraph.find("`", index)
        if opener < 0:
            break
        run_end = opener
        while run_end < length and paragraph[run_end] == "`":
            run_end += 1
        run = run_end - opener
        scan = run_end
        close = -1
        while True:
            candidate = paragraph.find("`", scan)
            if candidate < 0:
                break
            candidate_end = candidate
            while candidate_end < length and paragraph[candidate_end] == "`":
                candidate_end += 1
            if candidate_end - candidate == run:
                close = candidate_end
                break
            scan = candidate_end
        if close < 0:
            index = run_end
        else:
            spans.append((offset + opener, offset + close))
            index = close
    return spans


def growing_runs(size: int) -> str:
    """Runs of 1, 2, 3 ... backticks, each followed by a space. No run has a partner."""
    parts: list[str] = []
    total = 0
    length = 1
    while total < size:
        parts.append("`" * length + " ")
        total += length + 1
        length += 1
    return "".join(parts)


def cpu_seconds(work: Callable[[], object], tries: int = 2) -> float:
    """The least CPU time of a few runs; CPU time, so a pause of the machine does not count."""
    best = float("inf")
    for _ in range(tries):
        started = time.process_time()
        work()
        best = min(best, time.process_time() - started)
        if best < 0.2:
            break
    return best


class TestSameSpansAsTheSimpleScan:
    def test_every_text_of_up_to_fourteen_characters(self):
        """Backtick or not is all that counts, so two letters cover every shape of runs."""
        for size in range(15):
            for letters in product("`x", repeat=size):
                text = "".join(letters)
                assert li._inline_code_spans(text, 0) == simple_scan(text, 0), text

    def test_random_texts_with_runs_of_several_lengths(self):
        rng = random.Random(1122)
        for _ in range(3000):
            pieces = [
                "`" * rng.randint(1, 6) if rng.random() < 0.55 else rng.choice("x ab\n")
                for _ in range(rng.randint(0, 60))
            ]
            text = "".join(pieces)
            for offset in (0, 13):
                assert li._inline_code_spans(text, offset) == simple_scan(
                    text, offset
                ), text

    @pytest.mark.parametrize("offset", [0, 7, 1_000_000])
    def test_the_spans_move_by_the_offset(self, offset: int):
        text = "a `b` c ``d`` e"
        assert li._inline_code_spans(text, offset) == [
            (offset + 2, offset + 5),
            (offset + 8, offset + 13),
        ]


class TestKnownTexts:
    @pytest.mark.parametrize(
        ("text", "spans"),
        [
            ("", []),
            ("no code at all", []),
            ("`", []),
            ("``", []),
            ("`a`", [(0, 3)]),
            ("``a`` and `b`", [(0, 5), (10, 13)]),
            ("`a``", []),
            ("``a`", []),
            ("`a``b`", [(0, 6)]),
            ("``a`b`", [(3, 6)]),
            ("`a` `b` `c`", [(0, 3), (4, 7), (8, 11)]),
            ("` `` ` ``", [(0, 6)]),
            ("```a``` `b`", [(0, 7), (8, 11)]),
        ],
    )
    def test_spans(self, text: str, spans: list[tuple[int, int]]):
        assert li._inline_code_spans(text, 0) == spans

    def test_a_run_that_closes_a_span_cannot_open_the_next(self):
        assert li._inline_code_spans("`a` b `c`", 0) == [(0, 3), (6, 9)]
        assert li._inline_code_spans("`a`b`c`", 0) == [(0, 3), (4, 7)]


class TestTheCostStaysSmall:
    def test_runs_of_every_length_do_not_make_the_scan_quadratic(self):
        text = growing_runs(600_000)
        assert li._inline_code_spans(text, 0) == []
        assert cpu_seconds(lambda: li._inline_code_spans(text, 0)) < 1.0

    def test_the_same_holds_when_the_partner_comes_late(self):
        """Runs of 1 to N twice: the first run pairs with the first run of the second half."""
        half = growing_runs(300_000)
        text = half + half
        assert li._inline_code_spans(text, 0) == [(0, len(half) + 1)]
        assert cpu_seconds(lambda: li._inline_code_spans(text, 0)) < 1.0

    def test_unmatched_openers_in_front_of_a_long_tail(self):
        """Runs of 2, 3 ... 401 backticks have no partner, and 100,000 single runs follow.

        The first version read the whole tail again for each of those 400 openers.
        """
        head = "".join("`" * length + " " for length in range(2, 402))
        text = head + "` " * 100_000
        assert len(li._inline_code_spans(text, 0)) == 50_000
        assert cpu_seconds(lambda: li._inline_code_spans(text, 0)) < 1.0

    def test_a_prompt_with_such_a_paragraph_still_finds_the_image_behind_it(
        self, tmp_path: Path
    ):
        root = tmp_path / "root"
        root.mkdir()
        (root / "shot.png").write_bytes(PNG)
        roots = li.resolve_allowed_dirs([str(root)])
        prompt = growing_runs(600_000) + "![shot](shot.png)"
        started = time.process_time()
        result = li.prepare_prompt_images(prompt, TASK, roots)
        elapsed = time.process_time() - started
        assert len(result.images) == 1
        assert result.prompt.endswith(f"![shot]({li.image_url(TASK, 0)})")
        assert elapsed < 1.0
