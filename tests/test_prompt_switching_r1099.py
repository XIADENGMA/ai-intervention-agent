"""R1099: the sentences of the loop change with how many rounds nobody answered, and with the kind of task.

Two sentences of the feedback loop were one fixed string each:

* ``feedback.resubmit_prompt`` is what the AI reads when nobody answered a question (the person walked
  away, the wait ran out, the countdown of the page or the VS Code panel answered with it). It means "call
  the tool again". After the third, tenth, fiftieth round of it the AI reads the *same* words; a model
  that has learned to skip that sentence skips it again.
* ``feedback.prompt_suffix`` is added to every real answer. A review round and a coding round got the
  same one.

Now both can change (config keys ``resubmit_followups``, ``resubmit_mode``, ``prompt_suffix_presets``):

* The MCP process counts the rounds in a row that nobody answered (``server_feedback._UNANSWERED_STREAK``)
  and picks the sentence: round 1 says ``resubmit_prompt``, round k >= 2 says ``resubmit_followups[k-2]``;
  ``escalate`` keeps the last one, ``rotate`` goes back to the first. Without follow-ups every round says
  ``resubmit_prompt``, byte for byte what it said before.
* A round counts when the wait ran out, when the task was lost, and when the *countdown* answered. A countdown
  answer is an ordinary answer for the server (the AI reads it as the user's reply), so the page and the
  panel mark it: ``auto_resubmit=1`` on the submit form, kept by the route only when the answer is nothing but
  that sentence (no options, no images), passed on as ``auto_resubmit: true`` in the result. The marker is an
  explicit flag, never "the text equals the resubmit prompt": a person who types those very words is a
  person. A person's answer, a ``False``-ish flag, an ``"yes"`` string all clear the count; failures
  (``{"error": ...}``) neither count nor clear it.
* The suffix of an answer is the one of the first ``prompt_suffix_presets`` entry whose ``phase`` (task's
  ``loop_phase``) and ``label`` (task's ``header_label``) fit; none fits: ``prompt_suffix``. An empty
  ``suffix`` means "no suffix for such tasks".

What this file pins:

* A. the rules: the pickers (escalate, rotate, no follow-ups, the period of a rotation, every result is
  one of the configured sentences), the normalisers (what a config file or a REST body can hold), the
  matching of conditions (case, white space, code-point truncation at the limits of the task side);
* B. the settings: the section model, ``FeedbackConfig``, ``get_feedback_config``, the shipped template, the
  examples of the docs, a real round trip through ``ConfigManager`` (the engine writes a list of tables as
  ``[[...]]`` blocks and drops the inline ``= []`` line: a file must never hold both), and the reset;
* C. the MCP flow: what the AI reads at each round for the three kinds of round, which answers clear the
  count, which events leave it alone, the strictness of the marker, the suffix of the three answer shapes;
* D. the submit route: when ``auto_resubmit`` counts and when it is ignored, and that the stored result
  of every request without it is exactly what it was;
* E. the two clients: the page and the panel send ``auto_resubmit=1`` for the resubmit prompt alone and
  never for what a person did (typed text, options, images, the Submit button with the same words);
* F. structure: ``prompt_switching`` is a leaf (no ``pydantic``, no ``server_config`` at import: R20.10),
  the limits are the ones of the task side, the test counter is reset between tests.

Pattern: B (a setting must reach the reader the way the reader needs it).
"""

from __future__ import annotations

import asyncio
import io
import itertools
import json
import re
import subprocess
import sys
import tomllib
import unittest
from collections.abc import Iterator
from pathlib import Path
from typing import Any

import pytest
from flask.testing import FlaskClient
from mcp.types import TextContent

import ai_intervention_agent.server_config as server_config
import ai_intervention_agent.server_feedback as server
from ai_intervention_agent import prompt_switching, task_constants, task_queue
from ai_intervention_agent.config_manager import ConfigManager
from ai_intervention_agent.prompt_switching import (
    HEADER_LABEL_MAX_LENGTH,
    LOOP_LABEL_MAX_LENGTH,
    PROMPT_TEXT_MAX_LENGTH,
    RESUBMIT_FOLLOWUPS_MAX,
    RESUBMIT_MODE_DEFAULT,
    RESUBMIT_MODE_ESCALATE,
    RESUBMIT_MODE_ROTATE,
    RESUBMIT_MODES,
    SUFFIX_PRESETS_MAX,
    normalize_resubmit_followups,
    normalize_resubmit_mode,
    normalize_suffix_presets,
    pick_prompt_suffix,
    pick_resubmit_prompt,
)
from ai_intervention_agent.shared_types import FeedbackSectionConfig
from ai_intervention_agent.task_queue_singleton import get_task_queue
from ai_intervention_agent.web_ui import WebFeedbackUI
from tests.test_auto_submit_recommended_options_r715 import _vscode_source
from tests.test_countdown_sends_the_tasks_own_images_r936 import _form_sent
from tests.test_multi_task_poll_controller_lifecycle_r452 import _node_available
from tests.test_multi_task_poll_controller_lifecycle_r452 import (
    _run_node as _run_node_text,
)
from tests.test_notification_off_event_loop_r776 import _Harness
from tests.test_vscode_task_local_cache_prune_r452 import _extract_function

ROOT = Path(__file__).resolve().parents[1]
TEMPLATE = ROOT / "config.toml.default"
DOCS = (ROOT / "docs" / "configuration.md", ROOT / "docs" / "configuration.zh-CN.md")


# ---------------------------------------------------------------------------
# A. the rules
# ---------------------------------------------------------------------------


class TestPickResubmitPrompt:
    FIRST = "FIRST"

    @pytest.mark.parametrize(
        ("attempt", "followups", "mode", "expected"),
        [
            # The default: no follow-ups, every round is the first sentence, whatever the mode.
            (1, [], "escalate", "FIRST"),
            (2, [], "escalate", "FIRST"),
            (50, [], "rotate", "FIRST"),
            # Escalate: the follow-ups in order, then the last one for good.
            (1, ["F2", "F3"], "escalate", "FIRST"),
            (2, ["F2", "F3"], "escalate", "F2"),
            (3, ["F2", "F3"], "escalate", "F3"),
            (4, ["F2", "F3"], "escalate", "F3"),
            (1000, ["F2", "F3"], "escalate", "F3"),
            (2, ["only"], "escalate", "only"),
            (9, ["only"], "escalate", "only"),
            # Rotate: the first sentence and the follow-ups in turn, a period of len(followups) + 1.
            (1, ["F2", "F3"], "rotate", "FIRST"),
            (2, ["F2", "F3"], "rotate", "F2"),
            (3, ["F2", "F3"], "rotate", "F3"),
            (4, ["F2", "F3"], "rotate", "FIRST"),
            (5, ["F2", "F3"], "rotate", "F2"),
            (7, ["F2", "F3"], "rotate", "FIRST"),
            (2, ["only"], "rotate", "only"),
            (3, ["only"], "rotate", "FIRST"),
            (4, ["only"], "rotate", "only"),
            # Defensive: a count that is not positive is the first round.
            (0, ["F2"], "escalate", "FIRST"),
            (-3, ["F2"], "rotate", "FIRST"),
        ],
    )
    def test_the_sentence_of_each_round(
        self, attempt: int, followups: list[str], mode: str, expected: str
    ) -> None:
        assert pick_resubmit_prompt(attempt, self.FIRST, followups, mode) == expected

    @pytest.mark.parametrize("mode", [RESUBMIT_MODE_ESCALATE, RESUBMIT_MODE_ROTATE])
    @pytest.mark.parametrize("count", range(5))
    def test_every_round_says_one_of_the_configured_sentences(
        self, mode: str, count: int
    ) -> None:
        followups = [f"F{n}" for n in range(2, 2 + count)]
        allowed = {self.FIRST, *followups}
        for attempt in range(1, 80):
            assert pick_resubmit_prompt(attempt, self.FIRST, followups, mode) in allowed

    @pytest.mark.parametrize("count", range(1, 5))
    def test_escalate_never_goes_back(self, count: int) -> None:
        followups = [f"F{n}" for n in range(2, 2 + count)]
        order = [self.FIRST, *followups]
        indexes = [
            order.index(
                pick_resubmit_prompt(
                    attempt, self.FIRST, followups, RESUBMIT_MODE_ESCALATE
                )
            )
            for attempt in range(1, 40)
        ]
        assert indexes == sorted(indexes)
        assert indexes[-1] == len(order) - 1

    @pytest.mark.parametrize("count", range(1, 5))
    def test_rotate_repeats_with_a_period_of_one_more_than_the_follow_ups(
        self, count: int
    ) -> None:
        followups = [f"F{n}" for n in range(2, 2 + count)]
        period = count + 1
        said = [
            pick_resubmit_prompt(attempt, self.FIRST, followups, RESUBMIT_MODE_ROTATE)
            for attempt in range(1, 5 * period)
        ]
        for index in range(len(said) - period):
            assert said[index] == said[index + period]
        assert said[:period] == [self.FIRST, *followups]

    def test_an_unknown_mode_that_got_through_still_escalates(self) -> None:
        assert pick_resubmit_prompt(9, self.FIRST, ["F2", "F3"], "nonsense") == "F3"


class TestNormalizeResubmitMode:
    @pytest.mark.parametrize(
        ("raw", "expected"),
        [
            ("escalate", "escalate"),
            ("rotate", "rotate"),
            ("Rotate", "rotate"),
            ("  ROTATE\n", "rotate"),
            ("escalate ", "escalate"),
            ("", RESUBMIT_MODE_DEFAULT),
            ("shuffle", RESUBMIT_MODE_DEFAULT),
            ("rotate,escalate", RESUBMIT_MODE_DEFAULT),
            (None, RESUBMIT_MODE_DEFAULT),
            (True, RESUBMIT_MODE_DEFAULT),
            (1, RESUBMIT_MODE_DEFAULT),
            (["rotate"], RESUBMIT_MODE_DEFAULT),
            ({"mode": "rotate"}, RESUBMIT_MODE_DEFAULT),
        ],
    )
    def test_what_a_file_or_a_body_can_hold(self, raw: Any, expected: str) -> None:
        assert normalize_resubmit_mode(raw) == expected

    def test_the_default_is_a_mode_and_idempotent(self) -> None:
        assert RESUBMIT_MODE_DEFAULT in RESUBMIT_MODES
        for mode in RESUBMIT_MODES:
            assert normalize_resubmit_mode(normalize_resubmit_mode(mode)) == mode


class TestNormalizeResubmitFollowups:
    @pytest.mark.parametrize(
        ("raw", "expected"),
        [
            (None, []),
            ([], []),
            ((), []),
            (5, []),
            (True, []),
            ({"a": "b"}, []),
            ("", []),
            ("   ", []),
            ("one", ["one"]),
            (["a", "b"], ["a", "b"]),
            (("a", "b"), ["a", "b"]),
            (["a", "", "  ", "\n", "b"], ["a", "b"]),
            (["a", None, 3, ["x"], {"k": "v"}, "b"], ["a", "b"]),
            # Not stripped: a sentence may start or end with a line break on purpose.
            ([" a ", "\nb\n"], [" a ", "\nb\n"]),
        ],
    )
    def test_what_a_file_or_a_body_can_hold(
        self, raw: Any, expected: list[str]
    ) -> None:
        assert normalize_resubmit_followups(raw) == expected

    def test_at_most_twenty_sentences(self) -> None:
        raw = [f"s{n}" for n in range(50)]
        got = normalize_resubmit_followups(raw)
        assert RESUBMIT_FOLLOWUPS_MAX == 20
        assert got == raw[:20]

    def test_blank_entries_do_not_use_up_the_limit(self) -> None:
        raw = ["", "  "] * 30 + [f"s{n}" for n in range(25)]
        assert normalize_resubmit_followups(raw) == [f"s{n}" for n in range(20)]

    def test_a_sentence_is_cut_at_the_prompt_limit(self) -> None:
        long = "x" * (PROMPT_TEXT_MAX_LENGTH + 5)
        got = normalize_resubmit_followups([long, "y"])
        assert [len(item) for item in got] == [PROMPT_TEXT_MAX_LENGTH, 1]

    def test_the_cut_counts_code_points_not_utf16_units(self) -> None:
        got = normalize_resubmit_followups(
            ["\U0001f600" * (PROMPT_TEXT_MAX_LENGTH + 1)]
        )
        assert len(got[0]) == PROMPT_TEXT_MAX_LENGTH

    def test_it_is_idempotent_and_returns_a_fresh_list(self) -> None:
        raw = ["a", "", "b"]
        once = normalize_resubmit_followups(raw)
        assert normalize_resubmit_followups(once) == once
        assert once is not raw
        assert raw == ["a", "", "b"]


class TestNormalizeSuffixPresets:
    def test_a_well_formed_list_is_kept_in_order(self) -> None:
        raw = [
            {"phase": "review", "label": "", "suffix": "\nA"},
            {"phase": "", "label": "Auth", "suffix": ""},
            {"phase": "x", "label": "y", "suffix": "z"},
        ]
        assert normalize_suffix_presets(raw) == raw

    @pytest.mark.parametrize("raw", [None, 5, "text", True, 1.5, b"x"])
    def test_what_is_not_a_list_is_nothing(self, raw: Any) -> None:
        assert normalize_suffix_presets(raw) == []

    def test_a_tuple_is_a_list(self) -> None:
        assert normalize_suffix_presets(({"phase": "a", "suffix": "S"},)) == [
            {"phase": "a", "label": "", "suffix": "S"}
        ]

    def test_a_single_table_is_a_list_of_one(self) -> None:
        assert normalize_suffix_presets({"phase": "plan", "suffix": "S"}) == [
            {"phase": "plan", "label": "", "suffix": "S"}
        ]

    def test_entries_that_are_not_tables_are_dropped(self) -> None:
        raw = ["review", 3, None, ["phase", "x"], {"phase": "keep", "suffix": "S"}]
        assert normalize_suffix_presets(raw) == [
            {"phase": "keep", "label": "", "suffix": "S"}
        ]

    @pytest.mark.parametrize(
        "entry",
        [
            {},
            {"phase": "", "label": "", "suffix": ""},
            {"phase": "  ", "label": "\n", "suffix": ""},
            {"phase": None, "label": None, "suffix": None},
            {"phase": 3, "label": 4, "suffix": 5},
            {"unrelated": "x"},
        ],
    )
    def test_an_entry_with_no_condition_and_no_content_is_dropped(
        self, entry: dict[str, Any]
    ) -> None:
        assert normalize_suffix_presets([entry]) == []

    def test_a_catch_all_with_a_suffix_is_kept(self) -> None:
        assert normalize_suffix_presets([{"suffix": "S"}]) == [
            {"phase": "", "label": "", "suffix": "S"}
        ]

    def test_conditions_lose_their_white_space_and_the_suffix_does_not(self) -> None:
        got = normalize_suffix_presets(
            [{"phase": "  review\n", "label": " Auth ", "suffix": "\n  keep me \n"}]
        )
        assert got == [{"phase": "review", "label": "Auth", "suffix": "\n  keep me \n"}]

    def test_a_suffix_that_is_not_a_string_is_empty(self) -> None:
        assert normalize_suffix_presets([{"phase": "x", "suffix": 7}]) == [
            {"phase": "x", "label": "", "suffix": ""}
        ]

    def test_conditions_are_cut_where_the_task_side_cuts(self) -> None:
        got = normalize_suffix_presets(
            [{"phase": "p" * 100, "label": "l" * 100, "suffix": "S"}]
        )
        assert got[0]["phase"] == "p" * LOOP_LABEL_MAX_LENGTH
        assert got[0]["label"] == "l" * HEADER_LABEL_MAX_LENGTH

    def test_the_suffix_is_cut_at_the_prompt_limit(self) -> None:
        got = normalize_suffix_presets([{"suffix": "s" * (PROMPT_TEXT_MAX_LENGTH + 9)}])
        assert len(got[0]["suffix"]) == PROMPT_TEXT_MAX_LENGTH

    def test_at_most_twenty_entries(self) -> None:
        raw = [{"phase": f"p{n}", "suffix": "S"} for n in range(50)]
        assert SUFFIX_PRESETS_MAX == 20
        assert normalize_suffix_presets(raw) == [
            {"phase": f"p{n}", "label": "", "suffix": "S"} for n in range(20)
        ]

    def test_dropped_entries_do_not_use_up_the_limit(self) -> None:
        raw = [{}] * 40 + [{"phase": f"p{n}"} for n in range(25)]
        assert len(normalize_suffix_presets(raw)) == 20

    def test_extra_keys_are_ignored_and_the_result_is_always_three_strings(
        self,
    ) -> None:
        got = normalize_suffix_presets([{"phase": "x", "extra": "y", "label": None}])
        assert got == [{"phase": "x", "label": "", "suffix": ""}]
        assert set(got[0]) == set(prompt_switching.SUFFIX_PRESET_KEYS)

    def test_it_is_idempotent_and_does_not_touch_its_input(self) -> None:
        raw = [{"phase": " a ", "suffix": "S", "extra": 1}]
        once = normalize_suffix_presets(raw)
        assert normalize_suffix_presets(once) == once
        assert raw == [{"phase": " a ", "suffix": "S", "extra": 1}]


class TestPickPromptSuffix:
    DEFAULT = "\nDEFAULT"
    PRESETS: tuple[dict[str, str], ...] = (
        {"phase": "review", "label": "", "suffix": "\nREVIEW"},
        {"phase": "", "label": "Auth", "suffix": ""},
        {"phase": "plan", "label": "Auth", "suffix": "\nPLAN-AUTH"},
        {"phase": "", "label": "", "suffix": "\nCATCH-ALL"},
    )

    def pick(self, phase: Any, label: Any, presets: Any = None) -> str:
        chosen = self.PRESETS if presets is None else presets
        return pick_prompt_suffix(self.DEFAULT, chosen, phase, label)

    def test_no_presets_is_the_default(self) -> None:
        assert pick_prompt_suffix(self.DEFAULT, [], "review", "Auth") == self.DEFAULT
        assert pick_prompt_suffix(self.DEFAULT, (), None, None) == self.DEFAULT

    def test_a_phase_condition(self) -> None:
        assert self.pick("review", None) == "\nREVIEW"

    def test_a_label_condition_with_an_empty_suffix_means_no_suffix(self) -> None:
        assert self.pick(None, "Auth") == ""

    def test_the_first_entry_that_fits_wins(self) -> None:
        # Fits the first (phase review) and the second (label Auth): the first is above.
        assert self.pick("review", "Auth") == "\nREVIEW"
        # Fits the second (label Auth) before the third (plan + Auth).
        assert self.pick("plan", "Auth") == ""

    def test_both_conditions_must_fit(self) -> None:
        only_both = ({"phase": "plan", "label": "Auth", "suffix": "\nBOTH"},)
        assert self.pick("plan", "Auth", only_both) == "\nBOTH"
        assert self.pick("plan", "Other", only_both) == self.DEFAULT
        assert self.pick("other", "Auth", only_both) == self.DEFAULT
        assert self.pick("plan", None, only_both) == self.DEFAULT
        assert self.pick(None, "Auth", only_both) == self.DEFAULT

    def test_an_entry_with_no_conditions_is_a_catch_all(self) -> None:
        assert self.pick("anything", "else") == "\nCATCH-ALL"
        assert self.pick(None, None) == "\nCATCH-ALL"

    def test_nothing_fits_is_the_default(self) -> None:
        without_catch_all = self.PRESETS[:3]
        assert self.pick("deploy", "Billing", without_catch_all) == self.DEFAULT
        assert self.pick(None, None, without_catch_all) == self.DEFAULT

    def test_a_task_without_values_only_fits_an_entry_without_conditions(self) -> None:
        conditioned = ({"phase": "review", "label": "", "suffix": "S"},)
        assert self.pick(None, None, conditioned) == self.DEFAULT
        assert self.pick("", "", conditioned) == self.DEFAULT
        assert self.pick("   ", "\n", conditioned) == self.DEFAULT

    @pytest.mark.parametrize(
        "task_phase", ["review", "REVIEW", "Review", "  review  ", "\nreview\t"]
    )
    def test_case_and_surrounding_white_space_do_not_matter(
        self, task_phase: str
    ) -> None:
        assert self.pick(task_phase, None) == "\nREVIEW"

    def test_a_condition_with_stray_case_or_space_still_fits(self) -> None:
        loose = ({"phase": "  RevIew ", "label": "", "suffix": "S"},)
        assert self.pick("review", None, loose) == "S"

    def test_inner_white_space_is_not_ignored(self) -> None:
        spaced = ({"phase": "code review", "label": "", "suffix": "S"},)
        assert self.pick("code review", None, spaced) == "S"
        assert self.pick("codereview", None, spaced) == self.DEFAULT
        assert self.pick("code  review", None, spaced) == self.DEFAULT

    def test_the_task_value_is_cut_where_the_task_side_cuts_it(self) -> None:
        # The queue keeps 32 characters of a loop_phase: a longer one means its first 32.
        wanted = "p" * LOOP_LABEL_MAX_LENGTH
        entry = ({"phase": wanted, "label": "", "suffix": "S"},)
        assert self.pick(wanted + "tail", None, entry) == "S"
        long_label = "l" * HEADER_LABEL_MAX_LENGTH
        label_entry = ({"phase": "", "label": long_label, "suffix": "S"},)
        assert self.pick(None, long_label + "tail", label_entry) == "S"

    def test_a_condition_longer_than_the_limit_still_fits(self) -> None:
        # What the file holds is cut when it is read; a caller that skipped that must not lose the match.
        raw = ({"phase": "p" * 80, "label": "", "suffix": "S"},)
        assert self.pick("p" * 80, None, raw) == "S"
        assert self.pick("p" * LOOP_LABEL_MAX_LENGTH, None, raw) == "S"

    def test_a_label_condition_longer_than_the_limit_still_fits(self) -> None:
        raw = ({"phase": "", "label": "l" * 80, "suffix": "S"},)
        assert self.pick(None, "l" * 80, raw) == "S"
        assert self.pick(None, "l" * HEADER_LABEL_MAX_LENGTH, raw) == "S"
        assert self.pick(None, "l" * (HEADER_LABEL_MAX_LENGTH - 1), raw) == self.DEFAULT

    def test_the_cut_counts_code_points(self) -> None:
        emoji = "\U0001f600"
        entry = ({"phase": emoji * LOOP_LABEL_MAX_LENGTH, "label": "", "suffix": "S"},)
        assert self.pick(emoji * (LOOP_LABEL_MAX_LENGTH + 4), None, entry) == "S"

    def test_unicode_case_folding(self) -> None:
        entry = ({"phase": "STRASSE", "label": "", "suffix": "S"},)
        assert self.pick("Stra\u00dfe", None, entry) == "S"

    @pytest.mark.parametrize("value", [3, 1.5, True, ["review"], {"x": 1}, b"review"])
    def test_a_task_value_that_is_not_text_is_no_value(self, value: Any) -> None:
        conditioned = ({"phase": "review", "label": "", "suffix": "S"},)
        assert self.pick(value, None, conditioned) == self.DEFAULT

    @pytest.mark.parametrize(
        ("value", "condition"), [(3, "3"), (True, "true"), (1.5, "1.5")]
    )
    def test_a_task_value_that_only_prints_like_the_condition_does_not_fit(
        self, value: Any, condition: str
    ) -> None:
        entry = ({"phase": condition, "label": "", "suffix": "S"},)
        assert self.pick(value, None, entry) == self.DEFAULT
        label_entry = ({"phase": "", "label": condition, "suffix": "S"},)
        assert self.pick(None, value, label_entry) == self.DEFAULT

    def test_an_entry_whose_suffix_is_missing_means_no_suffix(self) -> None:
        no_suffix: Any = {"phase": "x", "label": ""}
        null_suffix: Any = {"phase": "x", "label": "", "suffix": None}
        assert pick_prompt_suffix("D", [no_suffix], "x", None) == ""
        assert pick_prompt_suffix("D", [null_suffix], "x", None) == ""


# ---------------------------------------------------------------------------
# B. the settings
# ---------------------------------------------------------------------------


class TestTheSectionModel:
    def test_the_defaults_change_nothing(self) -> None:
        section = FeedbackSectionConfig()
        assert section.resubmit_followups == []
        assert section.resubmit_mode == RESUBMIT_MODE_DEFAULT
        assert section.prompt_suffix_presets == []

    def test_assigned_values_are_read_the_same_way_every_time(self) -> None:
        section = FeedbackSectionConfig.model_validate(
            {
                "resubmit_followups": ["a", "", "b"],
                "resubmit_mode": " ROTATE ",
                "prompt_suffix_presets": [{"phase": " x "}, {}, "junk"],
            }
        )
        assert section.resubmit_followups == ["a", "b"]
        assert section.resubmit_mode == "rotate"
        assert section.prompt_suffix_presets == [
            {"phase": "x", "label": "", "suffix": ""}
        ]

    def test_garbage_falls_back_without_taking_the_section_down(self) -> None:
        section = FeedbackSectionConfig.model_validate(
            {
                "frontend_countdown": 123,
                "resubmit_followups": 7,
                "resubmit_mode": ["no"],
                "prompt_suffix_presets": "text",
            }
        )
        assert section.frontend_countdown == 123
        assert section.resubmit_followups == []
        assert section.resubmit_mode == RESUBMIT_MODE_DEFAULT
        assert section.prompt_suffix_presets == []

    def test_the_defaults_are_not_shared_between_instances(self) -> None:
        first = FeedbackSectionConfig()
        first.resubmit_followups.append("leak")
        first.prompt_suffix_presets.append({"phase": "leak"})
        second = FeedbackSectionConfig()
        assert second.resubmit_followups == []
        assert second.prompt_suffix_presets == []


class TestTheServerSideConfig:
    def test_feedback_config_reads_the_three_settings(self) -> None:
        config = server_config.FeedbackConfig.model_validate(
            {
                "timeout": 600,
                "auto_resubmit_timeout": 240,
                "resubmit_prompt": "P",
                "prompt_suffix": "S",
                "resubmit_followups": ["a", " ", "b"],
                "resubmit_mode": "Rotate",
                "prompt_suffix_presets": [{"label": " Auth ", "suffix": "x"}, 4],
            }
        )
        assert config.resubmit_followups == ["a", "b"]
        assert config.resubmit_mode == "rotate"
        assert config.prompt_suffix_presets == [
            {"phase": "", "label": "Auth", "suffix": "x"}
        ]

    def test_feedback_config_defaults_are_the_old_behaviour(self) -> None:
        config = server_config.FeedbackConfig(
            timeout=600,
            auto_resubmit_timeout=240,
            resubmit_prompt="P",
            prompt_suffix="S",
        )
        assert config.resubmit_followups == []
        assert config.resubmit_mode == RESUBMIT_MODE_DEFAULT
        assert config.prompt_suffix_presets == []

    def test_get_feedback_config_reads_them_from_the_section(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        class Manager:
            def get_section(self, name: str) -> dict[str, Any]:
                assert name == "feedback"
                return {
                    "backend_max_wait": 600,
                    "frontend_countdown": 240,
                    "resubmit_prompt": "FIRST",
                    "prompt_suffix": "\nS",
                    "resubmit_followups": ["F2", "", "F3"],
                    "resubmit_mode": "rotate",
                    "prompt_suffix_presets": [{"phase": "review", "suffix": "R"}],
                }

        monkeypatch.setattr(server_config, "get_config", lambda: Manager())
        config = server_config.get_feedback_config()
        assert config.resubmit_followups == ["F2", "F3"]
        assert config.resubmit_mode == "rotate"
        assert config.prompt_suffix_presets == [
            {"phase": "review", "label": "", "suffix": "R"}
        ]

    def test_get_feedback_config_with_a_section_from_before_this_round(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        class Manager:
            def get_section(self, name: str) -> dict[str, Any]:
                return {"resubmit_prompt": "FIRST", "prompt_suffix": "\nS"}

        monkeypatch.setattr(server_config, "get_config", lambda: Manager())
        config = server_config.get_feedback_config()
        assert (config.resubmit_prompt, config.prompt_suffix) == ("FIRST", "\nS")
        assert config.resubmit_followups == []
        assert config.resubmit_mode == RESUBMIT_MODE_DEFAULT
        assert config.prompt_suffix_presets == []

    def test_get_feedback_config_with_unusable_values(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        class Manager:
            def get_section(self, name: str) -> dict[str, Any]:
                return {
                    "resubmit_followups": {"not": "a list"},
                    "resubmit_mode": 12,
                    "prompt_suffix_presets": [None, "x", 3],
                }

        monkeypatch.setattr(server_config, "get_config", lambda: Manager())
        config = server_config.get_feedback_config()
        assert config.resubmit_followups == []
        assert config.resubmit_mode == RESUBMIT_MODE_DEFAULT
        assert config.prompt_suffix_presets == []

    def test_pick_resubmit_text_follows_the_configuration(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        config = server_config.FeedbackConfig(
            timeout=600,
            auto_resubmit_timeout=240,
            resubmit_prompt="FIRST",
            prompt_suffix="",
            resubmit_followups=["F2"],
            resubmit_mode="rotate",
        )
        monkeypatch.setattr(server_config, "get_feedback_config", lambda: config)
        assert [server_config.pick_resubmit_text("FIRST", n) for n in (1, 2, 3, 4)] == [
            "FIRST",
            "F2",
            "FIRST",
            "F2",
        ]

    def test_append_prompt_suffix_follows_the_task(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        config = server_config.FeedbackConfig(
            timeout=600,
            auto_resubmit_timeout=240,
            resubmit_prompt="FIRST",
            prompt_suffix="\nDEFAULT",
            prompt_suffix_presets=[
                {"phase": "review", "label": "", "suffix": "\nREVIEW"},
                {"phase": "", "label": "Auth", "suffix": ""},
            ],
        )
        monkeypatch.setattr(server_config, "get_feedback_config", lambda: config)
        append = server_config._append_prompt_suffix
        assert append("t") == "t\nDEFAULT"
        assert append("t", loop_phase="review") == "t\nREVIEW"
        assert append("t", header_label="Auth") == "t"
        assert append("t", loop_phase="other", header_label="Other") == "t\nDEFAULT"
        # Not added twice, whichever suffix applies.
        assert append("t\nREVIEW", loop_phase="review") == "t\nREVIEW"
        assert append("t\nDEFAULT") == "t\nDEFAULT"

    def test_parse_structured_response_passes_the_task_values_on(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        seen: list[tuple[str | None, str | None]] = []

        def fake(
            text: str, *, loop_phase: str | None = None, header_label: str | None = None
        ) -> str:
            seen.append((loop_phase, header_label))
            return text + "|suffix"

        monkeypatch.setattr(server_config, "_append_prompt_suffix", fake)
        blocks = server_config.parse_structured_response(
            {"user_input": "hi"}, loop_phase="plan", header_label="Auth"
        )
        assert isinstance(blocks[-1], TextContent)
        assert blocks[-1].text.endswith("|suffix")
        server_config.parse_structured_response({"user_input": "hi"})
        assert seen == [("plan", "Auth"), (None, None)]

    def test_the_task_values_are_keyword_only(self) -> None:
        parse: Any = server_config.parse_structured_response
        append: Any = server_config._append_prompt_suffix
        with pytest.raises(TypeError):
            parse({"user_input": "x"}, "plan")
        with pytest.raises(TypeError):
            append("x", "plan")


class TestTheShippedTemplate:
    def feedback(self) -> dict[str, Any]:
        return tomllib.loads(TEMPLATE.read_text(encoding="utf-8"))["feedback"]

    def test_the_template_ships_the_defaults(self) -> None:
        feedback = self.feedback()
        assert feedback["resubmit_followups"] == []
        assert feedback["resubmit_mode"] == RESUBMIT_MODE_DEFAULT
        assert feedback["prompt_suffix_presets"] == []

    def test_no_active_table_form_next_to_the_inline_default(self) -> None:
        # ``prompt_suffix_presets = []`` and ``[[feedback.prompt_suffix_presets]]`` in one file is a TOML
        # error (a key written twice) and takes the whole file down.
        active = [
            line
            for line in TEMPLATE.read_text(encoding="utf-8").splitlines()
            if line.startswith("[[feedback.prompt_suffix_presets")
        ]
        assert active == []

    def test_the_example_in_the_template_works_when_it_replaces_the_default_line(
        self,
    ) -> None:
        lines = TEMPLATE.read_text(encoding="utf-8").splitlines()
        start = next(
            index
            for index, line in enumerate(lines)
            if line.startswith("# prompt_suffix_presets = [")
        )
        end = next(index for index in range(start, len(lines)) if lines[index] == "# ]")
        example = [
            line[2:] if line.startswith("# ") else line[1:]
            for line in lines[start : end + 1]
        ]
        replaced = lines[:start] + example + lines[end + 1 :]
        # The line the template tells the reader to replace is the one right after the example.
        assert lines[end + 1] == "prompt_suffix_presets = []"
        del replaced[start + len(example)]
        presets = tomllib.loads("\n".join(replaced))["feedback"][
            "prompt_suffix_presets"
        ]
        assert presets, "the example holds entries"
        assert normalize_suffix_presets(presets) == [
            {
                "phase": "review",
                "label": "",
                "suffix": "\n请逐条对照 success_criteria 给出证据",
            },
            {"phase": "", "label": "Auth", "suffix": ""},
        ]

    def test_the_template_names_the_modes(self) -> None:
        text = TEMPLATE.read_text(encoding="utf-8")
        for mode in RESUBMIT_MODES:
            assert f'"{mode}"' in text


@pytest.mark.parametrize("doc", DOCS, ids=lambda path: path.name)
class TestTheDocs:
    @staticmethod
    def blocks(doc: Path) -> list[str]:
        text = doc.read_text(encoding="utf-8")
        return [
            block
            for block in re.findall(r"```toml\n(.*?)\n```", text, flags=re.S)
            if "prompt_suffix_presets" in block
        ]

    def test_the_example_is_valid_toml_and_means_what_the_text_says(
        self, doc: Path
    ) -> None:
        blocks = self.blocks(doc)
        assert len(blocks) == 1
        feedback = tomllib.loads(blocks[0])["feedback"]
        assert (
            normalize_resubmit_followups(feedback["resubmit_followups"])
            == feedback["resubmit_followups"]
        )
        assert len(feedback["resubmit_followups"]) == 2
        assert normalize_resubmit_mode(feedback["resubmit_mode"]) == "escalate"
        presets = normalize_suffix_presets(feedback["prompt_suffix_presets"])
        assert len(presets) == 2
        assert pick_prompt_suffix("D", presets, "review", None).startswith("\n")
        assert pick_prompt_suffix("D", presets, None, "Auth") == ""
        assert pick_prompt_suffix("D", presets, "other", "Other") == "D"

    def test_the_table_form_is_explained_and_the_inline_default_is_named(
        self, doc: Path
    ) -> None:
        text = doc.read_text(encoding="utf-8")
        assert "[[feedback.prompt_suffix_presets]]" in text
        assert "prompt_suffix_presets = []" in text


def _manager(tmp_path: Path) -> tuple[ConfigManager, Path]:
    path = tmp_path / "config.toml"
    path.write_bytes(TEMPLATE.read_bytes())
    return ConfigManager(str(path)), path


class TestARoundTripThroughTheConfigEngine:
    PRESETS = [
        {"phase": "review", "label": "", "suffix": "\n请逐条对照"},
        {"phase": "", "label": "Auth", "suffix": ""},
    ]

    def test_values_survive_a_save_and_a_reload(self, tmp_path: Path) -> None:
        manager, path = _manager(tmp_path)
        try:
            manager.update_section(
                "feedback",
                {
                    "resubmit_followups": ["F2", "F3"],
                    "resubmit_mode": "rotate",
                    "prompt_suffix_presets": self.PRESETS,
                },
            )
            manager.force_save()
        finally:
            manager.shutdown()
        # The file is valid TOML: the engine drops the inline ``= []`` line when it writes the tables.
        on_disk = tomllib.loads(path.read_text(encoding="utf-8"))["feedback"]
        assert on_disk["resubmit_followups"] == ["F2", "F3"]
        assert on_disk["resubmit_mode"] == "rotate"
        assert on_disk["prompt_suffix_presets"] == self.PRESETS

        reloaded = ConfigManager(str(path))
        try:
            section = FeedbackSectionConfig(**reloaded.get_section("feedback"))
        finally:
            reloaded.shutdown()
        assert section.resubmit_followups == ["F2", "F3"]
        assert section.resubmit_mode == "rotate"
        assert section.prompt_suffix_presets == self.PRESETS

    def test_clearing_the_list_removes_the_tables_again(self, tmp_path: Path) -> None:
        manager, path = _manager(tmp_path)
        try:
            manager.update_section("feedback", {"prompt_suffix_presets": self.PRESETS})
            manager.force_save()
            manager.update_section(
                "feedback", {"prompt_suffix_presets": [], "resubmit_followups": []}
            )
            manager.force_save()
        finally:
            manager.shutdown()
        text = path.read_text(encoding="utf-8")
        assert "[[feedback.prompt_suffix_presets]]" not in text
        on_disk = tomllib.loads(text)["feedback"]
        assert on_disk["prompt_suffix_presets"] == []
        assert on_disk["resubmit_followups"] == []

    def test_one_entry_can_be_deleted_for_good(self, tmp_path: Path) -> None:
        # A mapping would deep-merge on save and bring a deleted key back; a list is replaced.
        manager, path = _manager(tmp_path)
        try:
            manager.update_section("feedback", {"prompt_suffix_presets": self.PRESETS})
            manager.force_save()
            manager.update_section(
                "feedback", {"prompt_suffix_presets": self.PRESETS[:1]}
            )
            manager.force_save()
        finally:
            manager.shutdown()
        on_disk = tomllib.loads(path.read_text(encoding="utf-8"))["feedback"]
        assert on_disk["prompt_suffix_presets"] == self.PRESETS[:1]

    def test_the_other_keys_and_the_comments_stay(self, tmp_path: Path) -> None:
        manager, path = _manager(tmp_path)
        try:
            manager.update_section("feedback", {"resubmit_followups": ["F2"]})
            manager.force_save()
        finally:
            manager.shutdown()
        text = path.read_text(encoding="utf-8")
        on_disk = tomllib.loads(text)["feedback"]
        assert on_disk["backend_max_wait"] == 600
        assert on_disk["skill_dirs"] == ["auto"]
        assert "# 重调提示语的后续句子" in text


# ---------------------------------------------------------------------------
# C. the MCP flow
# ---------------------------------------------------------------------------


def _timeout() -> dict[str, Any]:
    """What the wait returns when it ran out or the task was lost: the resubmit prompt."""
    return {"text": "FIRST"}


def _countdown(text: str = "FIRST") -> dict[str, Any]:
    """The answer the countdown of the page or the panel submits (the route kept the marker)."""
    return {"user_input": text, "selected_options": [], "auto_resubmit": True}


def _person(text: str = "hello") -> dict[str, Any]:
    return {"user_input": text, "selected_options": []}


def _said(text: str, suffix: str = "\nSUFFIX") -> str:
    """What the AI reads for an answer whose text is ``text``."""
    return f"用户输入: {text}{suffix}"


class _Flow:
    """One MCP session: every ``round`` is a call of ``interactive_feedback`` whose wait ends with ``result``."""

    def __init__(self, monkeypatch: pytest.MonkeyPatch, **settings: Any) -> None:
        self.harness = _Harness(monkeypatch)
        self._results: list[dict[str, Any]] = []
        config = server_config.FeedbackConfig(
            timeout=600,
            auto_resubmit_timeout=240,
            resubmit_prompt=settings.get("prompt", "FIRST"),
            prompt_suffix=settings.get("suffix", "\nSUFFIX"),
            resubmit_followups=settings.get("followups", []),
            resubmit_mode=settings.get("mode", "escalate"),
            prompt_suffix_presets=settings.get("presets", []),
        )
        monkeypatch.setattr(server_config, "get_feedback_config", lambda: config)

        async def wait(_task_id: str, **_kwargs: Any) -> dict[str, Any]:
            return self._results.pop(0)

        monkeypatch.setattr(server, "wait_for_task_completion", wait)

    def round(self, result: Any, **task: str) -> str:
        self._results.append(result)

        async def run() -> list[Any]:
            return await server.interactive_feedback(
                message="hello",
                predefined_options=None,
                feedback_placeholder=None,
                header_label=task.get("header_label"),
                loop_id=None,
                loop_objective=None,
                loop_phase=task.get("loop_phase"),
                success_criteria=None,
                iteration_label=None,
                ctx=None,
            )

        blocks = asyncio.run(run())
        assert len(blocks) == 1
        return str(blocks[0].text)

    def rounds(self, *results: dict[str, Any]) -> list[str]:
        return [self.round(result) for result in results]


FOLLOWUPS = ["F2", "F3"]


class TestWhatTheAgentReadsWhenNobodyAnswers:
    def test_without_follow_ups_every_round_is_the_resubmit_prompt_as_before(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        flow = _Flow(monkeypatch)
        assert flow.rounds(*[_timeout()] * 5) == ["FIRST"] * 5

    def test_without_follow_ups_a_countdown_answer_is_left_exactly_as_the_client_sent_it(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        flow = _Flow(monkeypatch)
        # Even when the page fetched the sentence before the setting changed: no rewriting.
        assert flow.rounds(
            _countdown("OLD SENTENCE"), _countdown("FIRST"), _countdown("x")
        ) == [
            _said("OLD SENTENCE"),
            _said("FIRST"),
            _said("x"),
        ]

    def test_escalate_goes_through_the_follow_ups_and_keeps_the_last(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        flow = _Flow(monkeypatch, followups=FOLLOWUPS)
        assert flow.rounds(*[_timeout()] * 5) == ["FIRST", "F2", "F3", "F3", "F3"]

    def test_rotate_comes_back_to_the_first_sentence(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        flow = _Flow(monkeypatch, followups=FOLLOWUPS, mode="rotate")
        assert flow.rounds(*[_timeout()] * 7) == [
            "FIRST",
            "F2",
            "F3",
            "FIRST",
            "F2",
            "F3",
            "FIRST",
        ]

    def test_a_countdown_answer_is_a_round_nobody_answered(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        flow = _Flow(monkeypatch, followups=FOLLOWUPS)
        assert flow.rounds(*[_countdown()] * 4) == [
            _said("FIRST"),
            _said("F2"),
            _said("F3"),
            _said("F3"),
        ]

    def test_timeouts_and_countdown_answers_count_together(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        flow = _Flow(monkeypatch, followups=["F2", "F3", "F4"])
        assert flow.rounds(_timeout(), _countdown(), _timeout(), _countdown()) == [
            "FIRST",
            _said("F2"),
            "F3",
            _said("F4"),
        ]

    def test_a_countdown_answer_keeps_what_else_it_holds(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        flow = _Flow(monkeypatch, followups=FOLLOWUPS)
        flow.round(_timeout())
        answer = {
            "user_input": "FIRST",
            "selected_options": ["a"],
            "auto_resubmit": True,
        }
        text = flow.round(answer)
        assert text == "选择的选项:\n- a\n\n用户输入: F2\nSUFFIX"

    def test_the_settings_are_read_at_every_round(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        flow = _Flow(monkeypatch)
        assert flow.round(_timeout()) == "FIRST"
        changed = server_config.FeedbackConfig(
            timeout=600,
            auto_resubmit_timeout=240,
            resubmit_prompt="FIRST",
            prompt_suffix="\nSUFFIX",
            resubmit_followups=["NEW"],
        )
        monkeypatch.setattr(server_config, "get_feedback_config", lambda: changed)
        # The count (1 so far) goes on under the new settings: this is round 2.
        assert flow.round(_timeout()) == "NEW"


class TestWhichAnswersStartTheCountOver:
    def test_a_persons_answer_clears_it(self, monkeypatch: pytest.MonkeyPatch) -> None:
        flow = _Flow(monkeypatch, followups=FOLLOWUPS)
        assert flow.rounds(_timeout(), _timeout()) == ["FIRST", "F2"]
        assert flow.round(_person("hi")) == _said("hi")
        assert flow.rounds(_timeout(), _timeout()) == ["FIRST", "F2"]

    def test_a_person_who_types_the_resubmit_prompt_is_a_person(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        flow = _Flow(monkeypatch, followups=FOLLOWUPS)
        flow.round(_timeout())
        # Exactly the words of the resubmit prompt, but with no marker: not rewritten, and the count is over.
        assert flow.round(_person("FIRST")) == _said("FIRST")
        assert flow.round(_timeout()) == "FIRST"

    def test_a_person_who_types_a_follow_up_is_a_person(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        flow = _Flow(monkeypatch, followups=FOLLOWUPS)
        flow.rounds(_timeout(), _timeout(), _timeout())
        assert flow.round(_person("F2")) == _said("F2")
        assert flow.round(_timeout()) == "FIRST"

    @pytest.mark.parametrize(
        "marker", ["true", "True", "1", 1, "yes", "on", None, False, 0, "", [], {}]
    )
    def test_only_the_boolean_true_is_the_marker(
        self, monkeypatch: pytest.MonkeyPatch, marker: Any
    ) -> None:
        flow = _Flow(monkeypatch, followups=FOLLOWUPS)
        flow.round(_timeout())
        answer = {
            "user_input": "FIRST",
            "selected_options": [],
            "auto_resubmit": marker,
        }
        # Not the marker: read as the person's answer, as it always was; the count starts over.
        assert flow.round(answer) == _said("FIRST")
        assert flow.round(_timeout()) == "FIRST"

    def test_a_legacy_answer_clears_it(self, monkeypatch: pytest.MonkeyPatch) -> None:
        flow = _Flow(monkeypatch, followups=FOLLOWUPS)
        flow.rounds(_timeout(), _timeout())
        assert flow.round({"interactive_feedback": "legacy"}) == "legacy\nSUFFIX"
        assert flow.round(_timeout()) == "FIRST"

    def test_a_failure_neither_counts_nor_clears(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        flow = _Flow(monkeypatch, followups=FOLLOWUPS)
        assert flow.round(_timeout()) == "FIRST"
        # The reply to a failure is the old one (R857); the count of unanswered rounds is not touched.
        assert flow.round({"error": "the Web UI went away"}) == "FIRST"
        assert flow.round(_timeout()) == "F2"
        assert flow.round({"error": "again"}) == "FIRST"
        assert flow.round(_timeout()) == "F3"

    def test_the_count_is_one_for_the_whole_process(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        # A second AI conversation in the same MCP process shares the count (documented approximation).
        flow = _Flow(monkeypatch, followups=FOLLOWUPS)
        assert flow.round(_timeout(), header_label="one") == "FIRST"
        assert flow.round(_timeout(), header_label="two") == "F2"


class TestTheSuffixOfAnAnswer:
    PRESETS = [
        {"phase": "review", "label": "", "suffix": "\nREVIEW"},
        {"phase": "", "label": "Auth", "suffix": ""},
    ]

    def test_without_presets_the_suffix_is_the_one_it_was(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        flow = _Flow(monkeypatch)
        assert flow.round(_person(), loop_phase="review", header_label="Auth") == _said(
            "hello"
        )

    def test_the_phase_of_the_task_picks_the_suffix(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        flow = _Flow(monkeypatch, presets=self.PRESETS)
        assert flow.round(_person(), loop_phase="review") == _said("hello", "\nREVIEW")
        assert flow.round(_person(), loop_phase=" REVIEW ") == _said(
            "hello", "\nREVIEW"
        )

    def test_the_label_of_the_task_can_switch_the_suffix_off(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        flow = _Flow(monkeypatch, presets=self.PRESETS)
        assert flow.round(_person(), header_label="Auth") == "用户输入: hello"

    def test_a_task_that_fits_nothing_gets_the_default(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        flow = _Flow(monkeypatch, presets=self.PRESETS)
        assert flow.round(_person()) == _said("hello")
        assert flow.round(
            _person(), loop_phase="deploy", header_label="Billing"
        ) == _said("hello")

    def test_a_legacy_answer_gets_the_task_suffix_too(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        flow = _Flow(monkeypatch, presets=self.PRESETS)
        assert (
            flow.round({"interactive_feedback": "legacy"}, loop_phase="review")
            == "legacy\nREVIEW"
        )

    def test_an_answer_of_another_shape_gets_the_task_suffix_too(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        flow = _Flow(monkeypatch, presets=self.PRESETS)
        assert (
            flow.round({"unexpected": 1}, loop_phase="review")
            == "{'unexpected': 1}\nREVIEW"
        )
        assert flow.round("plain text", loop_phase="review") == "plain text\nREVIEW"
        assert flow.round("plain text", header_label="Auth") == "plain text"

    def test_a_countdown_answer_gets_the_task_suffix_too(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        flow = _Flow(monkeypatch, presets=self.PRESETS, followups=FOLLOWUPS)
        assert flow.round(_countdown(), loop_phase="review") == _said(
            "FIRST", "\nREVIEW"
        )
        assert flow.round(_countdown(), loop_phase="review") == _said("F2", "\nREVIEW")

    def test_the_timeout_text_has_no_suffix(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        flow = _Flow(monkeypatch, presets=self.PRESETS, followups=FOLLOWUPS)
        assert flow.round(_timeout(), loop_phase="review") == "FIRST"
        assert flow.round(_timeout(), loop_phase="review") == "F2"


# ---------------------------------------------------------------------------
# D. the submit route
# ---------------------------------------------------------------------------

LOOPBACK = {"REMOTE_ADDR": "127.0.0.1"}
PNG = b"\x89PNG\r\n\x1a\n" + bytes(64)
_numbers = itertools.count(1)


@pytest.fixture(scope="module")
def ui() -> WebFeedbackUI:
    instance = WebFeedbackUI(
        prompt="r1099", task_id="r1099-ui", auto_resubmit_timeout=0, port=19917
    )
    instance.app.config["TESTING"] = True
    instance.limiter.enabled = False
    object.__setattr__(instance, "shutdown_server", lambda: None)
    return instance


@pytest.fixture
def client(ui: WebFeedbackUI) -> FlaskClient:
    return ui.app.test_client()


@pytest.fixture
def task() -> Iterator[str]:
    shared = get_task_queue()
    task_id = f"r1099-task-{next(_numbers)}"
    assert shared.add_task(task_id=task_id, prompt="p", auto_resubmit_timeout=0)
    try:
        yield task_id
    finally:
        if shared.get_task(task_id) is not None:
            shared.remove_task(task_id)


def submit(client: FlaskClient, task_id: str, form: dict[str, Any]) -> Any:
    return client.post(
        f"/api/tasks/{task_id}/submit",
        data=form,
        content_type="multipart/form-data",
        environ_base=LOOPBACK,
        headers={"Accept-Language": "en"},
    )


def stored_result(task_id: str) -> dict[str, Any]:
    found = get_task_queue().get_task(task_id)
    assert found is not None
    assert found.result is not None
    return dict(found.result)


class TestTheSubmitRouteMarksACountdownAnswer:
    @pytest.mark.parametrize("flag", ["1", "true", "True", " TRUE ", "yes", "on"])
    def test_the_resubmit_prompt_alone_is_marked(
        self, client: FlaskClient, task: str, flag: str
    ) -> None:
        response = submit(
            client,
            task,
            {"feedback_text": "FIRST", "selected_options": "[]", "auto_resubmit": flag},
        )
        assert response.status_code == 200, response.get_data(as_text=True)[:200]
        assert stored_result(task) == {
            "user_input": "FIRST",
            "selected_options": [],
            "auto_resubmit": True,
        }

    @pytest.mark.parametrize(
        "flag", ["0", "false", "no", "off", "", "  ", "maybe", "2", "tru", "enabled"]
    )
    def test_anything_else_is_not_a_mark(
        self, client: FlaskClient, task: str, flag: str
    ) -> None:
        response = submit(
            client,
            task,
            {"feedback_text": "FIRST", "selected_options": "[]", "auto_resubmit": flag},
        )
        assert response.status_code == 200
        assert stored_result(task) == {"user_input": "FIRST", "selected_options": []}

    def test_no_flag_is_the_result_it_always_was(
        self, client: FlaskClient, task: str
    ) -> None:
        response = submit(
            client, task, {"feedback_text": "FIRST", "selected_options": "[]"}
        )
        assert response.status_code == 200
        assert stored_result(task) == {"user_input": "FIRST", "selected_options": []}

    @pytest.mark.parametrize("text", ["", " ", "\n\t "])
    def test_an_answer_with_no_text_is_never_marked(
        self, client: FlaskClient, task: str, text: str
    ) -> None:
        response = submit(
            client,
            task,
            {"feedback_text": text, "selected_options": "[]", "auto_resubmit": "1"},
        )
        assert response.status_code == 200
        assert "auto_resubmit" not in stored_result(task)

    def test_an_answer_with_options_is_never_marked(
        self, client: FlaskClient, task: str
    ) -> None:
        response = submit(
            client,
            task,
            {
                "feedback_text": "FIRST",
                "selected_options": '["a"]',
                "auto_resubmit": "1",
            },
        )
        assert response.status_code == 200
        assert stored_result(task) == {"user_input": "FIRST", "selected_options": ["a"]}

    def test_an_answer_with_an_image_is_never_marked(
        self, client: FlaskClient, task: str
    ) -> None:
        response = submit(
            client,
            task,
            {
                "feedback_text": "FIRST",
                "selected_options": "[]",
                "auto_resubmit": "1",
                "image_0": (io.BytesIO(PNG), "shot.png"),
            },
        )
        assert response.status_code == 200, response.get_data(as_text=True)[:200]
        result = stored_result(task)
        assert "auto_resubmit" not in result
        assert result["images"]

    def test_the_mark_does_not_change_the_text(
        self, client: FlaskClient, task: str
    ) -> None:
        # Line breaks are normalised (R1020) and nothing is stripped, marked or not.
        response = submit(
            client,
            task,
            {
                "feedback_text": "  FIRST\r\nline\n",
                "selected_options": "[]",
                "auto_resubmit": "1",
            },
        )
        assert response.status_code == 200
        assert stored_result(task)["user_input"] == "  FIRST\nline\n"

    def test_the_mark_is_read_from_the_form_only(
        self, client: FlaskClient, task: str
    ) -> None:
        response = client.post(
            f"/api/tasks/{task}/submit?auto_resubmit=1",
            data={"feedback_text": "FIRST", "selected_options": "[]"},
            content_type="multipart/form-data",
            environ_base=LOOPBACK,
        )
        assert response.status_code == 200
        assert "auto_resubmit" not in stored_result(task)

    def test_a_second_answer_is_still_refused_and_the_first_one_stays(
        self, client: FlaskClient, task: str
    ) -> None:
        first = submit(
            client,
            task,
            {"feedback_text": "FIRST", "selected_options": "[]", "auto_resubmit": "1"},
        )
        second = submit(
            client, task, {"feedback_text": "late", "selected_options": "[]"}
        )
        assert first.status_code == 200
        assert second.status_code == 409
        assert stored_result(task)["auto_resubmit"] is True


# ---------------------------------------------------------------------------
# E. the two clients
# ---------------------------------------------------------------------------


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestThePageMarksOnlyTheResubmitPrompt(unittest.TestCase):
    def test_the_countdown_with_nothing_of_the_reviewers_is_marked(self) -> None:
        forms = _form_sent("await autoSubmitTask('A');")
        self.assertEqual(
            forms,
            [
                [
                    ["feedback_text", "RESUBMIT"],
                    ["selected_options", "[]"],
                    ["auto_resubmit", "1"],
                ]
            ],
        )

    def test_the_countdown_with_typed_text_is_the_reviewers_answer(self) -> None:
        forms = _form_sent(
            "taskTextareaContents['A'] = 'typed'; await autoSubmitTask('A');"
        )
        self.assertEqual(
            forms, [[["feedback_text", "typed"], ["selected_options", "[]"]]]
        )

    def test_the_countdown_with_an_image_is_the_reviewers_answer(self) -> None:
        forms = _form_sent(
            "taskImages['A'] = [{ file: { name: 'for-A.png' } }]; await autoSubmitTask('A');"
        )
        self.assertEqual(len(forms), 1)
        self.assertNotIn("auto_resubmit", [entry[0] for entry in forms[0]])

    def test_the_submit_button_with_the_same_words_is_not_marked(self) -> None:
        forms = _form_sent("await submitTaskFeedback('A', 'RESUBMIT', [], []);")
        self.assertEqual(
            forms, [[["feedback_text", "RESUBMIT"], ["selected_options", "[]"]]]
        )

    def test_only_the_countdown_passes_the_flag(self) -> None:
        page = (ROOT / "src/ai_intervention_agent/static/js/multi_task.js").read_text(
            encoding="utf-8"
        )
        calls = re.findall(r"submitTaskFeedback\(([^;]*?)\);", page)
        flagged = [call for call in calls if call.rstrip().endswith("true")]
        self.assertEqual(len(flagged), 1, calls)


PANEL_PRELUDE = """
const requests = [];
let submitInFlight = false;
let submitBackoffUntilMs = 0;
let submitBtnDefaultHtml = '';
let currentConfig = { task_id: 'A' };
let activeTaskId = 'A';
const SERVER_URL = 'http://server.invalid';
const SUBMIT_TIMEOUT_MS = 5000;
const SUBMIT_BTN_SPINNER_HTML = '';
const SUBMIT_BTN_FALLBACK_HTML = '';
const document = { getElementById() { return null; } };
const vscode = { postMessage() {} };
function t(key) { return key; }
function log() {}
function logError() {}
function showToast() {}
function applySubmitBackoffUi() {}
function stopCountdown() {}
function requestImmediateRefresh() {}
function appendUploadedImagesToFormData() { return { appended: 0, dropped: 0 }; }
function renderUploadedImages() {}
function syncImagesToTaskCache() {}
function finishSuccessfulSubmit() { return true; }
async function readSubmitFailure() { return { reason: '', code: '' }; }
globalThis.setTimeout = () => 0;
globalThis.clearTimeout = () => {};
globalThis.fetch = async (url, options) => {
  const entries = [];
  options.body.forEach((value, key) => entries.push([key, String(value)]));
  requests.push({ url, entries });
  return { ok: true, status: 200 };
};
"""


def _panel_submit(case_js: str) -> list[dict[str, Any]]:
    source = _vscode_source()
    script = (
        "(async () => {\n"
        + PANEL_PRELUDE
        + "\n"
        + _extract_function(source, "submitWithData")
        + "\n"
        + case_js
        + "\nprocess.stdout.write(JSON.stringify(requests));"
        + "\n})().catch((err) => { console.error(err && err.stack ? err.stack : err); process.exit(1); });"
    )
    return json.loads(_run_node_text(script))


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestThePanelMarksOnlyTheResubmitPrompt(unittest.TestCase):
    def test_the_countdown_answer_is_marked(self) -> None:
        requests = _panel_submit("await submitWithData('RESUBMIT', [], 'A', true);")
        self.assertEqual(
            requests,
            [
                {
                    "url": "http://server.invalid/api/tasks/A/submit",
                    "entries": [
                        ["feedback_text", "RESUBMIT"],
                        ["selected_options", "[]"],
                        ["auto_resubmit", "1"],
                        ["task_id", "A"],
                    ],
                }
            ],
        )

    def test_the_submit_button_is_never_marked_not_even_for_the_same_words(
        self,
    ) -> None:
        requests = _panel_submit(
            "await submitWithData('RESUBMIT', [], 'A'); await submitWithData('typed', ['a'], 'A', false);"
        )
        self.assertEqual(len(requests), 2)
        for request in requests:
            self.assertNotIn(
                "auto_resubmit", [entry[0] for entry in request["entries"]]
            )

    def test_only_the_countdown_passes_the_flag(self) -> None:
        source = _vscode_source()
        calls = re.findall(r"submitWithData\(([^)\n]*)\)", source)
        flagged = [call for call in calls if call.rstrip().endswith("true")]
        # One call site: the answer made of the fetched resubmit prompt (the Submit button and the typed
        # answer of a countdown never pass it).
        self.assertEqual(flagged, ["defaultMessage, [], taskId, true"], calls)


# ---------------------------------------------------------------------------
# F. structure
# ---------------------------------------------------------------------------


class TestStructure:
    def test_the_module_is_a_leaf_that_a_cold_start_can_import(self) -> None:
        code = (
            "import sys\n"
            "import ai_intervention_agent.prompt_switching\n"
            "heavy = [name for name in ('pydantic', 'fastmcp', 'mcp', 'ai_intervention_agent.server_config',"
            " 'ai_intervention_agent.shared_types') if name in sys.modules]\n"
            "assert not heavy, heavy\n"
        )
        done = subprocess.run(
            [sys.executable, "-c", code],
            capture_output=True,
            text=True,
            cwd=ROOT,
            timeout=60,
        )
        assert done.returncode == 0, done.stderr

    def test_the_limits_are_the_ones_of_the_task_side(self) -> None:
        assert HEADER_LABEL_MAX_LENGTH == task_constants.HEADER_LABEL_MAX_LENGTH
        assert LOOP_LABEL_MAX_LENGTH == task_constants.LOOP_LABEL_MAX_LENGTH
        assert (
            task_queue.HEADER_LABEL_MAX_LENGTH == task_constants.HEADER_LABEL_MAX_LENGTH
        )
        assert PROMPT_TEXT_MAX_LENGTH == server_config.PROMPT_MAX_LENGTH

    def test_the_modes_are_listed_once_and_the_default_is_one_of_them(self) -> None:
        assert RESUBMIT_MODES == (RESUBMIT_MODE_ESCALATE, RESUBMIT_MODE_ROTATE)
        assert RESUBMIT_MODE_DEFAULT == RESUBMIT_MODE_ESCALATE

    def test_a_hit_is_counted(self) -> None:
        assert server._UNANSWERED_STREAK.hit() == 1
        assert server._UNANSWERED_STREAK.hit() == 2

    def test_the_next_test_starts_from_zero(self) -> None:
        # The autouse fixture of conftest.py clears both counters, so tests cannot affect each other.
        assert server._UNANSWERED_STREAK.hit() == 1
        assert server._FAILURE_STREAK.hit() == 1

    def test_the_two_counters_are_separate(self) -> None:
        assert server._UNANSWERED_STREAK is not server._FAILURE_STREAK
        server._FAILURE_STREAK.hit()
        assert server._UNANSWERED_STREAK.hit() == 1
