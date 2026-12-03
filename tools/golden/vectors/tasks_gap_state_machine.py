"""Record the state machine that `tests/test_state_machine_gaps_r40.py` reads.

The Python module `state_machine.py` holds the three tables that the page shares. The record has
the tables, the sets that `flatten_targets` and `list_all_states` give, every machine that can
be made from a kind and a state, every move and every reset from each state to each name, and
two scripts of listeners. An error is recorded as its type and whether its text names the word
that the caller got wrong. The Rust crate replays them on `aiia_ui_core::state_machine`.
"""

from __future__ import annotations

import sys
from functools import partial
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).parent))

from _util import tricky_strings, write_vectors

from ai_intervention_agent import state_machine as sm

KINDS = ("connection", "content", "interaction")
WRONG_KINDS = (
    "nonexistent_kind",
    "",
    "Connection",
    "toString",
    "__proto__",
    " content",
)
WRONG_STATES = ("ghost", "", "Idle", "toString", "__proto__", " idle", "ready ")


def recording(machine: sm.StateMachine) -> list[list[str]]:
    """The list that gets `[before, after]` for every change of `machine` from now on."""
    calls: list[list[str]] = []
    machine.on_change(lambda before, after: calls.append([before, after]))
    return calls


def named_listener(calls: list[list[str]], name: str) -> Any:
    """A listener that adds `[name, before, after]` to `calls`."""
    return lambda before, after: calls.append([name, before, after])


def all_states() -> list[str]:
    seen: list[str] = []
    for states in sm.list_all_states().values():
        for state in states:
            if state not in seen:
                seen.append(state)
    return seen


def outcome(call: Any, word: str) -> dict[str, Any]:
    """The value, or the type of the error. A text with a quote or a control character is written
    in `repr` form by Python and as it is by the page, so only a plain word is looked for."""
    try:
        value = call()
    except Exception as error:
        plain = repr(word) == f"'{word}'"
        return {
            "error": type(error).__name__,
            "names_the_word": (word in str(error)) if plain else None,
        }
    return {"ok": value}


def tables() -> dict[str, Any]:
    return {
        "transitions": {
            kind: [[src, list(targets)] for src, targets in rules.items()]
            for kind, rules in sm.TRANSITIONS.items()
        },
        "states": {kind: list(states) for kind, states in sm.list_all_states().items()},
        "flatten": {kind: sorted(sm.flatten_targets(kind)) for kind in KINDS},
        "pairs": [list(pair) for pair in sm._iter_all_states()],
        "copy_of_transitions": {
            kind: [[src, list(targets)] for src, targets in rules.items()]
            for kind, rules in sm.list_transitions().items()
        },
    }


def flatten_cases() -> list[dict[str, Any]]:
    kinds = [*KINDS, *WRONG_KINDS, *tricky_strings(40, 6)]
    return [
        {
            "kind": kind,
            "out": outcome(lambda kind=kind: sorted(sm.flatten_targets(kind)), kind),
        }
        for kind in kinds
    ]


def create_cases() -> list[dict[str, Any]]:
    names = [*all_states(), *WRONG_STATES, *tricky_strings(41, 4)]
    cases = []
    for kind in [*KINDS, *WRONG_KINDS]:
        for initial in names:

            def make(kind: str = kind, initial: str = initial) -> list[str]:
                machine = sm.StateMachine(kind, initial=initial)
                return [machine.kind, machine.status]

            word = kind if kind not in sm.TRANSITIONS else initial
            cases.append({"kind": kind, "initial": initial, "out": outcome(make, word)})
    return cases


def move_cases() -> list[dict[str, Any]]:
    names = [*all_states(), "ghost", ""]
    cases = []
    for kind in KINDS:
        for initial in sm.list_all_states()[kind]:
            for target in names:
                machine = sm.StateMachine(kind, initial=initial)
                calls = recording(machine)
                result = outcome(partial(machine.transition, target), target)
                cases.append(
                    {
                        "kind": kind,
                        "initial": initial,
                        "target": target,
                        "out": result,
                        "status": machine.status,
                        "calls": calls,
                    }
                )
    return cases


def reset_cases() -> list[dict[str, Any]]:
    names = [*all_states(), *WRONG_STATES, *tricky_strings(42, 4)]
    cases = []
    for kind in KINDS:
        for initial in sm.list_all_states()[kind]:
            for to in names:
                machine = sm.StateMachine(kind, initial=initial)
                calls = recording(machine)
                result = outcome(partial(machine.reset, to), to)
                cases.append(
                    {
                        "kind": kind,
                        "initial": initial,
                        "to": to,
                        "out": result,
                        "status": machine.status,
                        "calls": calls,
                    }
                )
    return cases


def unsubscribe_scripts() -> list[dict[str, Any]]:
    """Each script is run on a `content` machine that starts at `skeleton`. A step is a move, a
    subscription of a named listener, or a call of the closure that a subscription gave back."""
    scripts: list[list[list[str]]] = [
        [["on", "a"], ["off", "a"], ["off", "a"], ["move", "loading"]],
        [["on", "a"], ["off", "a"], ["off", "a"], ["off", "a"], ["move", "ready"]],
        [["on", "a"], ["on", "b"], ["off", "a"], ["off", "a"], ["move", "loading"]],
        [["on", "a"], ["on", "b"], ["off", "b"], ["move", "loading"], ["off", "b"]],
        [
            ["on", "a"],
            ["move", "loading"],
            ["off", "a"],
            ["move", "ready"],
            ["off", "a"],
        ],
        [["off", "a"], ["move", "loading"]],
        [["on", "a"], ["on", "a"], ["off", "a"], ["move", "loading"]],
    ]
    out = []
    for script in scripts:
        machine = sm.StateMachine("content", initial="skeleton")
        handles: dict[str, Any] = {}
        calls: list[list[str]] = []
        raised: list[str] = []
        for verb, argument in script:
            if verb == "on":
                name = argument
                handles[name] = machine.on_change(named_listener(calls, name))
            elif verb == "off":
                try:
                    if argument in handles:
                        handles[argument]()
                except Exception as error:
                    raised.append(type(error).__name__)
            else:
                machine.transition(argument)
        out.append(
            {
                "script": script,
                "calls": calls,
                "raised": raised,
                "status": machine.status,
            }
        )
    return out


def main() -> None:
    write_vectors(
        "tasks_gap_state_machine",
        {
            "tables": tables(),
            "flatten": flatten_cases(),
            "create": create_cases(),
            "moves": move_cases(),
            "resets": reset_cases(),
            "unsubscribe": unsubscribe_scripts(),
        },
    )


if __name__ == "__main__":
    main()
