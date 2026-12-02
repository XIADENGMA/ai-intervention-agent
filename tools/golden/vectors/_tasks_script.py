"""Builders for the steps of a task queue script, shared by the queue recorders.

`_tasks_harness` lists the steps and their fields. These helpers only spell them.
"""

from __future__ import annotations

from typing import Any

START = 1767225600.25
LIMITS = {"max_extends": 3, "min_seconds": 10, "max_seconds": 300}


def add(
    task_id: str, prompt: str | dict[str, Any] = "prompt", **fields: Any
) -> dict[str, Any]:
    return {"op": "add", "task_id": task_id, "prompt": prompt, **fields}


def step(op: str, **fields: Any) -> dict[str, Any]:
    return {"op": op, **fields}


def advance(seconds: float) -> dict[str, Any]:
    return step("advance", seconds=seconds)


def complete(task_id: str, result: dict[str, Any] | None = None) -> dict[str, Any]:
    default = {"user_input": "answer", "selected_options": [], "images": []}
    return step(
        "complete", task_id=task_id, result=default if result is None else result
    )


def extend(
    task_id: str, seconds: int, typing: int | None = None, **limits: int
) -> dict[str, Any]:
    return step(
        "extend",
        task_id=task_id,
        seconds=seconds,
        typing_max_extends=typing,
        **{**LIMITS, **limits},
    )


def scenario(
    name: str, steps: list[dict[str, Any]], max_tasks: int = 10, **extra: Any
) -> dict[str, Any]:
    return {
        "name": name,
        "max_tasks": max_tasks,
        "start": START,
        "steps": steps,
        **extra,
    }
