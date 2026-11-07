"""R1043: the Markdown export keeps every task in its own block, whatever the prompt contains.

``GET /api/tasks/export?format=markdown`` writes each task as a heading with the id and the status in
code spans, the prompt inside a fenced block of four backticks, and the result inside a second one.
Four is enough for most prompts, but a prompt that shows an example of Markdown (the product is
about prompts) carries its own four-backtick fence:

    Intro
    ````markdown
    ```python
    print(1)
    ```
    ````
    Outro

The first of those lines closed the export's fence, the text after it was read as Markdown, and the last
line opened a fence that never closed: every task after it, headings and all, came out as one block of
code. The same goes for a task id with a backtick in it (the id starts with the name of the workspace
folder, and a folder may be called anything), which cut the code span of the heading short.

Now the fence is one backtick longer than the longest run of backticks inside the text (four at least,
as before), and the id goes into a code span whose delimiter is longer than any run in it, padded with
a space when it starts or ends with a backtick (the CommonMark rules).

The parse-based tests read the export back with markdown-it (``CommonMark``): each prompt must come out
as one code block with exactly the text that was put in, and every task keeps its heading.
"""

from __future__ import annotations

import json
import random
import re
from typing import Any

import pytest

PORT = 19561

NESTED_FENCE_PROMPT = (
    "Intro\n````markdown\n```python\nprint(1)\n```\n````\nOutro **bold**"
)


@pytest.fixture(scope="module")
def client() -> Any:
    from ai_intervention_agent.web_ui import WebFeedbackUI

    ui = WebFeedbackUI(prompt="r1043 base", task_id="r1043-base", port=PORT)
    ui.app.config["TESTING"] = True
    ui.limiter.enabled = False
    return ui.app.test_client()


@pytest.fixture(autouse=True)
def empty_queue(client: Any) -> None:  # the client fixture builds the app first
    from ai_intervention_agent.task_queue_singleton import get_task_queue

    get_task_queue().clear_all_tasks()


def _add(task_id: str, prompt: str) -> None:
    from ai_intervention_agent.task_queue_singleton import get_task_queue

    get_task_queue().add_task(
        task_id=task_id,
        prompt=prompt,
        predefined_options=None,
        auto_resubmit_timeout=240,
        predefined_options_defaults=None,
    )


def _export(client: Any) -> str:
    response = client.get("/api/tasks/export?format=markdown")
    assert response.status_code == 200
    return response.get_data(as_text=True)


def _tokens(text: str) -> list[Any]:
    markdown_it = pytest.importorskip("markdown_it")
    return markdown_it.MarkdownIt("commonmark").parse(text)


def _fences(tokens: list[Any]) -> list[Any]:
    return [token for token in tokens if token.type == "fence"]


def _headings(tokens: list[Any]) -> list[Any]:
    """The inline token of every second-level heading."""
    found = []
    for index, token in enumerate(tokens):
        if token.type == "heading_open" and token.tag == "h2":
            found.append(tokens[index + 1])
    return found


def _longest_run(text: str) -> int:
    return max((len(run) for run in re.findall(r"`+", text)), default=0)


# ---------------------------------------------------------------------------------------------
# The prompt block
# ---------------------------------------------------------------------------------------------


def test_a_prompt_with_its_own_four_backtick_fence_stays_one_block(client: Any) -> None:
    _add("r1043-nested", NESTED_FENCE_PROMPT)
    _add("r1043-after", "the task after it")
    tokens = _tokens(_export(client))

    prompts = [token for token in _fences(tokens) if token.info.strip() == "markdown"]
    assert [token.content.rstrip("\n") for token in prompts] == [
        NESTED_FENCE_PROMPT,
        "the task after it",
    ]
    # Nothing else of the document turned into code, and both tasks kept their heading.
    assert len(_fences(tokens)) == 2
    assert len(_headings(tokens)) == 2


@pytest.mark.parametrize("run", [3, 4, 5, 6, 12])
def test_the_fence_is_longer_than_any_run_of_backticks_in_the_prompt(
    client: Any, run: int
) -> None:
    prompt = "before\n" + "`" * run + "\nafter"
    _add("r1043-run", prompt)
    _add("r1043-next", "next")
    text = _export(client)

    opening = re.search(r"^(`+)markdown$", text, re.MULTILINE)
    assert opening is not None
    assert len(opening.group(1)) == max(4, run + 1)

    tokens = _tokens(text)
    prompts = [token for token in _fences(tokens) if token.info.strip() == "markdown"]
    assert [token.content.rstrip("\n") for token in prompts] == [prompt, "next"]
    assert len(_headings(tokens)) == 2


def test_a_backtick_in_the_middle_of_a_line_counts_too(client: Any) -> None:
    prompt = "use ````` inside a sentence, then `code` and ``more``"
    _add("r1043-inline", prompt)
    text = _export(client)

    opening = re.search(r"^(`+)markdown$", text, re.MULTILINE)
    assert opening is not None
    assert len(opening.group(1)) == _longest_run(prompt) + 1


def test_an_ordinary_prompt_keeps_the_four_backtick_fence_it_always_had(
    client: Any,
) -> None:
    _add("r1043-plain", "just words\n\n```js\ncode()\n```\n\nmore words")
    text = _export(client)

    assert (
        "\n````markdown\njust words\n\n```js\ncode()\n```\n\nmore words\n````\n" in text
    )


# ---------------------------------------------------------------------------------------------
# The heading
# ---------------------------------------------------------------------------------------------


def _heading_code_spans(tokens: list[Any]) -> list[list[str]]:
    return [
        [child.content for child in inline.children if child.type == "code_inline"]
        for inline in _headings(tokens)
    ]


@pytest.mark.parametrize(
    "task_id",
    ["my`proj-1", "``x-1", "x-1``", "`", "a``b`c", "`lead", "trail`"],
)
def test_an_id_with_backticks_stays_in_the_code_span_of_its_heading(
    client: Any, task_id: str
) -> None:
    _add(task_id, "prompt")
    tokens = _tokens(_export(client))

    assert _heading_code_spans(tokens) == [
        [task_id, "active"]
    ]  # a lone task is the active one


def test_an_ordinary_id_keeps_its_plain_code_spans(client: Any) -> None:
    _add("r1043-plain-id", "prompt")
    text = _export(client)

    assert "\n## Task `r1043-plain-id` — `active`\n" in text


# ---------------------------------------------------------------------------------------------
# The two helpers on their own, read back by markdown-it for many strings
# ---------------------------------------------------------------------------------------------


def _samples(alphabet: str, count: int, longest: int) -> list[str]:
    """The same pseudo-random strings on every run (no seed from the clock)."""
    rng = random.Random(1043)
    strings = {"", "`", "``", "```", "` `", " ", "a", "`a`", "a`", "`a", " a ", "  "}
    while len(strings) < count:
        length = rng.randint(1, longest)
        strings.add("".join(rng.choice(alphabet) for _ in range(length)))
    return sorted(strings)


def test_a_code_span_reads_back_as_the_text_it_was_made_from() -> None:
    from ai_intervention_agent.web_ui_routes.task import _markdown_code_span

    wrong = []
    checked = 0
    for text in _samples("`a b", 400, 10):
        if text.strip(" ") == "":
            continue  # CommonMark cannot keep a code span that is all spaces
        checked += 1
        inline = _tokens(_markdown_code_span(text))[1]
        kinds = [child.type for child in inline.children]
        if kinds != ["code_inline"] or inline.children[0].content != text:
            wrong.append(text)
    assert checked >= 300
    assert wrong == []


def test_a_fence_holds_the_text_it_was_made_for_as_one_block() -> None:
    from ai_intervention_agent.web_ui_routes.task import _markdown_fence

    wrong = []
    samples = _samples("`a ~\n", 400, 14)
    for text in samples:
        fence = _markdown_fence(text)
        tokens = _tokens(f"{fence}markdown\n{text}\n{fence}\n\nafter\n")
        fences = _fences(tokens)
        ends_in_paragraph = [token.type for token in tokens][-3:] == [
            "paragraph_open",
            "inline",
            "paragraph_close",
        ]
        if not (
            len(fence) >= 4
            and len(fence) > _longest_run(text)
            and len(fences) == 1
            and fences[0].info == "markdown"
            and fences[0].content == text + "\n"
            and ends_in_paragraph
        ):
            wrong.append(text)
    assert len(samples) >= 400
    assert wrong == []


# ---------------------------------------------------------------------------------------------
# The result block (already safe: JSON text has no line of backticks; it must stay so)
# ---------------------------------------------------------------------------------------------


def test_a_result_with_backticks_stays_one_block(client: Any) -> None:
    from ai_intervention_agent.task_queue_singleton import get_task_queue

    _add("r1043-result", "prompt")
    result = {
        "user_input": "````\n```python\nx\n```\n````",
        "selected_options": [],
        "images": [],
    }
    get_task_queue().complete_task("r1043-result", result)
    _add("r1043-last", "last")
    tokens = _tokens(_export(client))

    results = [token for token in _fences(tokens) if token.info.strip() == "json"]
    assert [json.loads(token.content) for token in results] == [result]
    assert len(_headings(tokens)) == 2
