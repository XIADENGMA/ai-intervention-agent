"""Record vectors for the task queue: seeded random sequences of operations.

The scripted vectors check the rules one at a time. These check how the rules combine. A seed
builds a script of 150 to 250 steps from a weighted mix of operations over a small pool of ids,
so adds collide, answers reach tasks in every state, and time passes between steps. Some steps
wreck the snapshot file, forge one, or delete it just before a restart. A step records a short
digest of the full state, and the last step records the state itself.

Rerun the recorder and the output is the same bytes: a seed fixes every choice.
"""

from __future__ import annotations

import json
import random
import sys
from datetime import UTC, datetime, timedelta, timezone
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).parent))

from _tasks_harness import record
from _tasks_script import add, advance, complete, extend, step
from _util import write_vectors

SEEDS = range(1, 41)
IDS = ["a", "b", "c", "d", "e", "f", "g", "h"]
LOOP_IDS = [None, "L0", "L1", "L2", " L1 ", "", "   ", "L" * 80]
TEXTS = [
    None,
    "",
    "   ",
    "plain",
    "  padded  ",
    "tab\there",
    "\u591a\u5b57\u8282",
    "emoji \U0001f600",
    "\u00a0nbsp\u00a0",
    "x" * 40,
    "y" * 600,
]
PROMPTS = [
    "",
    " ",
    "Hello",
    "\u591a\u5b57\u8282 prompt",
    "line1\nline2",
    "p" * 5000,
]
OPTIONS = [None, [], ["a"], ["a", "b", "c"], ["\u591a", "x y"]]
DEFAULTS = [None, [], [True], [False, True], [True, False, True]]
TIMEOUTS = [240, 240, 240, 0, 10, 30, 3600, 7200, -1, 5]
IMAGES = [
    [],
    [None],
    [{"mime": "image/png", "size": 3}],
    [{"mime": "image/jpeg", "size": 1}, None, {"mime": "image/gif", "size": 0}],
]
RESULTS: list[dict[str, Any]] = [
    {"user_input": "yes", "selected_options": ["a"], "images": []},
    {"user_input": "", "selected_options": [], "images": []},
    {
        "user_input": "\u591a\u5b57\u8282",
        "selected_options": ["x", "y"],
        "images": [{"mime_type": "image/png"}],
    },
    {},
    {"user_input": 5},
    {"feedback": "from feedback", "selected_options": "a"},
    {"user_input": None, "selected_options": None, "images": None},
    {"user_input": "z" * 300, "selected_options": ["o" * 300, 7]},
]
ADVANCES = [0.0, 0.1, 0.5, 1, 2, 3.25, 5, 9.9, 10, 10.1, 15, 29.999, 30, 31, 60, 241]
KINDS = {
    "op_add": 24,
    "op_complete": 20,
    "op_activate": 6,
    "op_remove": 5,
    "op_extend": 12,
    "op_freeze": 4,
    "op_update_timeout_all": 2,
    "op_clear_completed": 5,
    "op_clear_all": 1,
    "op_cleanup": 8,
    "op_cleanup_throttled": 3,
    "op_advance": 12,
    "op_restart": 3,
    "op_crash": 3,
    "op_get": 3,
}
SNAPSHOT = "tasks.json"


class Script:
    def __init__(self, seed: int) -> None:
        self.seed = seed
        self.rng = random.Random(seed)
        self.start = (
            1796200000.0
            + self.rng.randrange(0, 2_000_000)
            + self.rng.randrange(0, 1_000_000) / 1e6
        )
        self.max_tasks = self.rng.choice([1, 2, 3, 5, 8, 10])
        self.now = self.start
        self.steps: list[dict[str, Any]] = []
        # Ids that were added lately. The script does not know which adds worked, but most
        # of these ids name a task that still exists, so targeted steps hit real tasks.
        self.recent: list[str] = []

    def build(self) -> dict[str, Any]:
        for _ in range(self.rng.randrange(150, 251)):
            kind = self.rng.choices(list(KINDS), list(KINDS.values()))[0]
            getattr(self, kind)()
        return {
            "name": f"seed{self.seed}",
            "max_tasks": self.max_tasks,
            "start": self.start,
            "digest": True,
            "steps": self.steps,
        }

    def pick_id(self) -> str:
        roll = self.rng.random()
        if roll < 0.03:
            return ""
        if roll < 0.08:
            return "zz"
        if self.recent and roll < 0.85:
            return self.rng.choice(self.recent)
        return self.rng.choice(IDS)

    def new_id(self) -> str:
        roll = self.rng.random()
        if roll < 0.04:
            return ""
        fresh = [task_id for task_id in IDS if task_id not in self.recent]
        task_id = self.rng.choice(fresh if fresh and roll < 0.9 else IDS)
        self.recent = [*self.recent[-5:], task_id]
        return task_id

    def iso(self, when: float, zone: str = "utc") -> str:
        if zone == "naive":
            return datetime.fromtimestamp(when, UTC).replace(tzinfo=None).isoformat()
        tz = UTC if zone == "utc" else timezone(timedelta(hours=8))
        return datetime.fromtimestamp(when, tz).isoformat()

    def op_add(self) -> None:
        rng = self.rng
        fields: dict[str, Any] = {}

        def maybe(chance: float, key: str, pool: list[Any]) -> None:
            if rng.random() < chance:
                fields[key] = rng.choice(pool)

        maybe(0.5, "options", OPTIONS)
        maybe(0.3, "defaults", DEFAULTS)
        maybe(0.5, "timeout", TIMEOUTS)
        maybe(0.15, "explicit", [True, False])
        maybe(0.3, "placeholder", TEXTS)
        maybe(0.3, "header", TEXTS)
        maybe(0.15, "images", IMAGES)
        if rng.random() < 0.45:
            fields["loop_id"] = rng.choice(LOOP_IDS)
            maybe(0.7, "objective", TEXTS)
            maybe(0.5, "phase", TEXTS)
            maybe(0.5, "criteria", TEXTS)
            maybe(0.5, "iteration", TEXTS)
        self.steps.append(add(self.new_id(), rng.choice(PROMPTS), **fields))

    def op_complete(self) -> None:
        self.steps.append(complete(self.pick_id(), self.rng.choice(RESULTS)))

    def op_activate(self) -> None:
        self.steps.append(step("activate", task_id=self.pick_id()))

    def op_remove(self) -> None:
        self.steps.append(step("remove", task_id=self.pick_id()))

    def op_get(self) -> None:
        self.steps.append(step("get", task_id=self.pick_id()))

    def op_extend(self) -> None:
        rng = self.rng
        self.steps.append(
            extend(
                self.pick_id(),
                rng.choice([-5, 0, 9, 10, 60, 120, 300, 301, 1000]),
                rng.choice([None, None, 0, 2, 5]),
                max_extends=rng.choice([0, 1, 3, 10]),
                min_seconds=rng.choice([1, 10, 30]),
                max_seconds=rng.choice([60, 300, 3600]),
            )
        )

    def op_freeze(self) -> None:
        self.steps.append(step("freeze", task_id=self.pick_id()))

    def op_update_timeout_all(self) -> None:
        seconds = self.rng.choice([0, 10, 30, 240, 3600, 9999, -3])
        self.steps.append(step("update_timeout_all", seconds=seconds))

    def op_clear_completed(self) -> None:
        self.steps.append(step("clear_completed"))

    def op_clear_all(self) -> None:
        self.recent = []
        self.steps.append(step("clear_all"))

    def op_cleanup(self) -> None:
        self.steps.append(step("cleanup", age=self.rng.choice([-1, 0, 1, 5, 10, 30])))

    def op_cleanup_throttled(self) -> None:
        self.steps.append(
            step(
                "cleanup_throttled",
                age=self.rng.choice([-1, 0, 5, 10]),
                throttle=self.rng.choice([0.0, 1.0, 5.0, 30.0]),
            )
        )

    def op_advance(self) -> None:
        seconds = self.rng.choice(ADVANCES)
        self.now += seconds
        self.steps.append(advance(seconds))

    def op_restart(self) -> None:
        self.steps.append(step("restart"))

    def op_crash(self) -> None:
        self.recent = []
        roll = self.rng.random()
        if roll < 0.15:
            self.steps.append(step("delete_file", name=SNAPSHOT))
        elif roll < 0.70:
            text = self.rng.choice(
                ["", "{", "[]", "null", '{"version":2,"tasks":[]}', '{"tasks":[]}']
            )
            self.steps.append(step("write_file", name=SNAPSHOT, text=text))
        elif roll < 0.78:
            self.steps.append(step("write_file", name=SNAPSHOT, b64="gP8="))
        else:
            self.steps.append(step("write_file", name=SNAPSHOT, text=self.forged()))
        self.steps.append(step("restart"))

    def forged(self) -> str:
        """A snapshot as a person or an older version might have left it, damage included."""
        rng = self.rng
        tasks = []
        for _ in range(rng.randrange(0, 4)):
            age = rng.choice([0, 1, 30, 120, 239, 240, 241, 5000, -30])
            zone = rng.choices(["utc", "east", "naive"], [10, 3, 1])[0]
            item: dict[str, Any] = {
                "task_id": rng.choice([*IDS, ""]),
                "prompt": rng.choice([prompt for prompt in PROMPTS if prompt]),
                "predefined_options": rng.choice(OPTIONS),
                "predefined_options_defaults": rng.choice(DEFAULTS),
                "auto_resubmit_timeout": rng.choice(TIMEOUTS),
                "auto_resubmit_timeout_explicit": rng.choice([True, False]),
                "created_at": self.iso(self.now - age, zone),
                "status": rng.choice(["pending", "active", "completed"]),
                "feedback_placeholder": rng.choice(TEXTS),
                "header_label": rng.choice(TEXTS),
                "loop_id": rng.choice(LOOP_IDS),
                "loop_objective": rng.choice(TEXTS),
                "loop_phase": rng.choice(TEXTS),
                "success_criteria": rng.choice(TEXTS),
                "iteration_label": rng.choice(TEXTS),
            }
            if rng.random() < 0.1:
                damage = rng.choice(
                    [
                        ("created_at", None),
                        ("prompt", ""),
                        ("auto_resubmit_timeout", "abc"),
                        ("predefined_options", [1]),
                        ("predefined_options_defaults", ["maybe"]),
                    ]
                )
                if damage[1] is None:
                    del item[damage[0]]
                else:
                    item[damage[0]] = damage[1]
            tasks.append(item)
        data: dict[str, Any] = {
            "version": rng.choices([1, 2], [19, 1])[0],
            "active_task_id": rng.choice([None, "", "a", "b", "zz", 7, ["a"]]),
            "tasks": tasks,
            "loop_history": self.forged_loops(),
        }
        saved = rng.choices(["fresh", "none", "empty", "garbage"], [10, 3, 2, 1])[0]
        if saved == "fresh":
            data["saved_at"] = self.iso(self.now - 5)
        elif saved == "empty":
            data["saved_at"] = ""
        elif saved == "garbage":
            data["saved_at"] = "not a date"
        return json.dumps(data, ensure_ascii=False, separators=(",", ":"))

    def forged_loops(self) -> Any:
        rng = self.rng
        if rng.random() < 0.5:
            return rng.choice([None, [], "x", {}])
        loops: dict[str, Any] = {}
        for loop_id in rng.sample(["L0", "L1", "L2", " ", "L3"], rng.randrange(1, 4)):
            rounds: list[Any] = [
                {
                    "task_id": rng.choice(IDS),
                    "completed_at": self.iso(self.now - rng.randrange(0, 500)),
                    "verdict": {"user_input": rng.choice(TEXTS), "image_count": 0},
                }
                for _ in range(rng.randrange(0, 4))
            ]
            if rng.random() < 0.2:
                rounds.append("junk")
            loops[loop_id] = rng.choice(
                [
                    {
                        "objective": rng.choice(TEXTS),
                        "success_criteria": rng.choice(TEXTS),
                        "updated_at": self.iso(self.now - 50),
                        "rounds": rounds,
                    },
                    {"rounds": rounds},
                    "not a bucket",
                    {"objective": 5, "rounds": "x"},
                ]
            )
        return loops


def scenarios() -> list[dict[str, Any]]:
    return [Script(seed).build() for seed in SEEDS]


def main() -> None:
    data = {"python": sys.version.split()[0], "scenarios": record(scenarios())}
    write_vectors("tasks_random", data)


if __name__ == "__main__":
    main()
