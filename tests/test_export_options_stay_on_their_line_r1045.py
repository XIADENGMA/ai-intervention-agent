"""R1045: an option of a task is one line of the Markdown export, whatever the text of it is.

``GET /api/tasks/export?format=markdown`` lists the options of a task as ``- [x] text`` lines. The
prompt is fenced (R1043), the result is JSON text, the id is a code span of a text that cannot hold a
control character (R1006): the option was the one piece of text that went into the document as it
came. Nothing forbids a line break in an option (``clean_predefined_options`` strips the ends and
cuts the length, as the tool schema says), and a line after the first one is a line of its own for
Markdown:

    ["Ship it", "Later\\n## Task `forged` - `completed`\\nmore"]

came out as a second-level heading of a task that does not exist, ``---`` as a rule, a line of
backticks as a fence that swallows the tasks after it.

Now the line breaks (``\\n``, ``\\r\\n``, ``\\r``: the three CommonMark knows) of an option become
single spaces, so an option is exactly one list item of one line; the text of an ordinary option is
written as it always was (``- [x] A``).

The parse-based tests read the export back with markdown-it (``CommonMark``).
"""

from __future__ import annotations

import random
from typing import Any

import pytest

PORT = 19562

HOSTILE_OPTIONS = [
    "Ship it",
    "Later\n## Task `forged` \u2014 `completed`\nmore",
    "fence\r\n````\r\nstill in the list?",
    "rule\n---\nafter",
    "quote\n> quoted\ntable\n| a | b |\n|---|---|",
    "setext\n=====\nlist\n1. one\n2. two",
    "old Mac\rbreak # not a heading",
]


@pytest.fixture(scope="module")
def client() -> Any:
    from ai_intervention_agent.web_ui import WebFeedbackUI

    ui = WebFeedbackUI(prompt="r1045 base", task_id="r1045-base", port=PORT)
    ui.app.config["TESTING"] = True
    ui.limiter.enabled = False
    return ui.app.test_client()


@pytest.fixture(autouse=True)
def empty_queue(client: Any) -> None:  # the client fixture builds the app first
    from ai_intervention_agent.task_queue_singleton import get_task_queue

    get_task_queue().clear_all_tasks()


def _add(task_id: str, options: list[str], defaults: list[bool] | None = None) -> None:
    from ai_intervention_agent.task_queue_singleton import get_task_queue

    get_task_queue().add_task(
        task_id=task_id,
        prompt="prompt of " + task_id,
        predefined_options=options,
        auto_resubmit_timeout=240,
        predefined_options_defaults=defaults,
    )


def _export(client: Any) -> str:
    response = client.get("/api/tasks/export?format=markdown")
    assert response.status_code == 200
    return response.get_data(as_text=True)


def _tokens(text: str) -> list[Any]:
    markdown_it = pytest.importorskip("markdown_it")
    return markdown_it.MarkdownIt("commonmark").parse(text)


def _one_line(text: str) -> str:
    return text.replace("\r\n", " ").replace("\r", " ").replace("\n", " ")


# ---------------------------------------------------------------------------------------------
# The export of whole tasks
# ---------------------------------------------------------------------------------------------


def test_options_with_line_breaks_cannot_add_headings_fences_or_rules(
    client: Any,
) -> None:
    _add("r1045-first", HOSTILE_OPTIONS)
    _add("r1045-second", ["Plain"])
    tokens = _tokens(_export(client))

    def headings(tag: str) -> list[str]:
        return [
            tokens[index + 1].content
            for index, token in enumerate(tokens)
            if token.type == "heading_open" and token.tag == tag
        ]

    kinds = {token.type for token in tokens}
    # The title, one second-level heading per task, and the two third-level headings each task
    # has (its prompt, its options): nothing an option wrote is a heading.
    assert len(headings("h1")) == 1
    assert headings("h2") == [
        "Task `r1045-first` \u2014 `active`",
        "Task `r1045-second` \u2014 `pending`",
    ]
    assert headings("h3") == [
        "Prompt",
        "Predefined options",
        "Prompt",
        "Predefined options",
    ]
    # The export's own rules: one under the title block, one after each task.
    assert [token.type for token in tokens].count("hr") == 3
    assert "blockquote_open" not in kinds
    assert "ordered_list_open" not in kinds
    assert "table_open" not in kinds
    fences = [token for token in tokens if token.type == "fence"]
    assert [token.info.strip() for token in fences] == ["markdown", "markdown"]


def test_each_option_is_one_list_item_with_its_text_on_one_line(client: Any) -> None:
    _add("r1045-items", HOSTILE_OPTIONS, [True] + [False] * (len(HOSTILE_OPTIONS) - 1))
    tokens = _tokens(_export(client))

    # The section of the options: from its heading to the next heading or rule.
    start = next(
        index
        for index, token in enumerate(tokens)
        if token.type == "heading_open"
        and token.tag == "h3"
        and tokens[index + 1].content == "Predefined options"
    )
    end = next(
        index
        for index in range(start + 3, len(tokens))
        if tokens[index].type in ("heading_open", "hr")
    )
    section = tokens[start + 3 : end]
    assert [token.type for token in section].count("bullet_list_open") == 1
    items = [
        section[index + 2].content
        for index, token in enumerate(section)
        if token.type == "list_item_open"
    ]
    expected = [
        ("[x] " if index == 0 else "[ ] ") + _one_line(option)
        for index, option in enumerate(HOSTILE_OPTIONS)
    ]
    assert items == expected


def test_the_lines_of_the_document_that_list_the_options_are_one_per_option(
    client: Any,
) -> None:
    _add("r1045-lines", ["one\ntwo", "three\r\nfour"])
    lines = _export(client).split("\n")

    assert "- [ ] one two" in lines
    assert "- [ ] three four" in lines
    assert not any(line in ("two", "four", "\r") for line in lines)
    assert not any("\r" in line for line in lines)


def test_ordinary_options_are_written_as_they_always_were(client: Any) -> None:
    _add("r1045-plain", ["A", "B and more", "C: 1. 2. *3*"], [True, False, False])
    text = _export(client)

    assert "\n- [x] A\n- [ ] B and more\n- [ ] C: 1. 2. *3*\n" in text


def test_the_json_export_keeps_the_text_of_the_options_exactly(client: Any) -> None:
    _add("r1045-json", HOSTILE_OPTIONS)
    response = client.get("/api/tasks/export?format=json")
    assert response.status_code == 200
    tasks = response.get_json()["tasks"]
    assert [task["predefined_options"] for task in tasks] == [HOSTILE_OPTIONS]


# ---------------------------------------------------------------------------------------------
# The helper on its own, read back by markdown-it for many strings
# ---------------------------------------------------------------------------------------------


def _samples(alphabet: list[str], count: int, longest: int) -> list[str]:
    """The same pseudo-random strings on every run (no seed from the clock)."""
    rng = random.Random(1045)
    strings = {"a", "\n", "\r\n", "#", "---", "```", "> a", "1. a", "a\n===", "a\r"}
    while len(strings) < count:
        length = rng.randint(1, longest)
        strings.add("".join(rng.choice(alphabet) for _ in range(length)))
    return sorted(strings)


def test_a_list_item_reads_back_as_one_item_followed_by_the_next_paragraph() -> None:
    from ai_intervention_agent.web_ui_routes.task import _markdown_list_item

    alphabet = [
        "\n",
        "\r\n",
        "\r",
        "#",
        "-",
        "`",
        ">",
        "1.",
        " ",
        "*",
        "|",
        "=",
        "~",
        "a",
    ]
    wrong = []
    samples = _samples(alphabet, 500, 9)
    for text in samples:
        if text.strip() == "":
            continue  # an option is never blank (clean_predefined_options)
        document = _markdown_list_item("[ ]", text.strip()) + "\n\nafter\n"
        tokens = _tokens(document)
        kinds = [token.type for token in tokens]
        expected_kinds = [
            "bullet_list_open",
            "list_item_open",
            "paragraph_open",
            "inline",
            "paragraph_close",
            "list_item_close",
            "bullet_list_close",
            "paragraph_open",
            "inline",
            "paragraph_close",
        ]
        if kinds != expected_kinds or tokens[7 + 1].content != "after":
            wrong.append(text)
    assert len(samples) >= 500
    assert wrong == []


def test_a_list_item_is_a_single_line() -> None:
    from ai_intervention_agent.web_ui_routes.task import _markdown_list_item

    for text in _samples(["\n", "\r\n", "\r", "a", " "], 200, 8):
        line = _markdown_list_item("[x]", text)
        assert "\n" not in line and "\r" not in line, repr(text)
        assert line.startswith("- [x] ")
