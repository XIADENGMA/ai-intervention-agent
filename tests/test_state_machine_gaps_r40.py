"""``state_machine`` 边界与错误路径（``on_change`` 双取消、``reset``、
``flatten_targets``、``validate_transition_table``、``_iter_all_states`` 等）。

状态机在 Python 与前端共享；误用或错配时必须 fail loud，不能静默吞错。
"""

from __future__ import annotations

import unittest
from unittest.mock import patch

from ai_intervention_agent.state_machine import (
    TRANSITIONS,
    ConnectionStatus,
    ContentStatus,
    InteractionPhase,
    StateMachine,
    _iter_all_states,
    flatten_targets,
    list_all_states,
    validate_transition_table,
)


class TestStateMachineKindProperty(unittest.TestCase):
    """``StateMachine.kind`` is readable."""

    def test_kind_property_returns_constructor_arg(self) -> None:
        sm = StateMachine("connection", initial=ConnectionStatus.IDLE)
        self.assertEqual(sm.kind, "connection")

    def test_kind_property_for_each_kind(self) -> None:
        kinds_initials = {
            "connection": ConnectionStatus.IDLE,
            "content": ContentStatus.SKELETON,
            "interaction": InteractionPhase.VIEWING,
        }
        for kind, initial in kinds_initials.items():
            with self.subTest(kind=kind):
                sm = StateMachine(kind, initial=initial)
                self.assertEqual(sm.kind, kind)


class TestStateMachineUnsubscribeIdempotent(unittest.TestCase):
    """Unsubscribe from ``on_change`` must be safe to call more than once."""

    def test_double_unsubscribe_is_safe(self) -> None:
        sm = StateMachine("content", initial=ContentStatus.SKELETON)
        unsub = sm.on_change(lambda _p, _n: None)
        unsub()
        # Second call must not raise if listener already removed
        unsub()  # not raising == passing

    def test_unsubscribe_after_listener_already_dropped(self) -> None:
        """Unsubscribe still must not raise if listeners were cleared elsewhere."""
        sm = StateMachine("interaction", initial=InteractionPhase.VIEWING)
        unsub = sm.on_change(lambda _p, _n: None)
        sm._listeners.clear()
        unsub()  # 同样不能 raise


class TestStateMachineResetValidation(unittest.TestCase):
    """``reset`` rejects targets that are invalid for this machine kind."""

    def test_reset_to_unknown_state_raises(self) -> None:
        sm = StateMachine("connection", initial=ConnectionStatus.IDLE)
        with self.assertRaises(ValueError) as ctx:
            sm.reset("ghost")
        self.assertIn("ghost", str(ctx.exception))

    def test_reset_to_other_kind_state_raises(self) -> None:
        """Cannot reset a connection machine to a content-only state."""
        sm = StateMachine("connection", initial=ConnectionStatus.IDLE)
        with self.assertRaises(ValueError):
            sm.reset(ContentStatus.SKELETON)


class TestFlattenTargetsUnknownKind(unittest.TestCase):
    """``flatten_targets`` raises on unknown kind."""

    def test_unknown_kind_raises(self) -> None:
        with self.assertRaises(ValueError) as ctx:
            flatten_targets("nonexistent_kind")
        self.assertIn("nonexistent_kind", str(ctx.exception))

    def test_known_kinds_return_targets(self) -> None:
        """Known kinds return a non-empty target set."""
        for kind in ("connection", "content", "interaction"):
            with self.subTest(kind=kind):
                targets = flatten_targets(kind)
                self.assertIsInstance(targets, set)
                self.assertGreater(len(targets), 0)


class TestValidateTransitionTableErrors(unittest.TestCase):
    """``validate_transition_table`` raises when src or target is not in the legal list."""

    def test_invalid_src_state_raises_runtime_error(self) -> None:
        bad = dict(TRANSITIONS)
        bad["connection"] = {
            "this_is_not_a_legal_state": (ConnectionStatus.IDLE,),
        }
        with patch("ai_intervention_agent.state_machine.TRANSITIONS", bad):
            with self.assertRaises(RuntimeError) as ctx:
                validate_transition_table()
        self.assertIn("起始态", str(ctx.exception))
        self.assertIn("this_is_not_a_legal_state", str(ctx.exception))

    def test_invalid_target_state_raises_runtime_error(self) -> None:
        bad = dict(TRANSITIONS)
        bad["connection"] = {
            ConnectionStatus.IDLE: ("ghost_target",),
        }
        with patch("ai_intervention_agent.state_machine.TRANSITIONS", bad):
            with self.assertRaises(RuntimeError) as ctx:
                validate_transition_table()
        self.assertIn("迁移目标", str(ctx.exception))
        self.assertIn("ghost_target", str(ctx.exception))


class TestIterAllStatesDebugHelper(unittest.TestCase):
    """``_iter_all_states`` lists every (kind, state) pair."""

    def test_yields_every_kind_state_pair(self) -> None:
        pairs = list(_iter_all_states())
        # Every pair from _iter_all_states appears in list_all_states
        all_states = list_all_states()
        for kind, state in pairs:
            with self.subTest(kind=kind, state=state):
                self.assertIn(state, all_states[kind])

    def test_total_count_matches_flat_state_set(self) -> None:
        pairs = list(_iter_all_states())
        all_states = list_all_states()
        expected_total = sum(len(states) for states in all_states.values())
        self.assertEqual(
            len(pairs),
            expected_total,
            "_iter_all_states 的元组总数应当 = 所有 (kind, state) 对的笛卡尔和",
        )

    def test_every_kind_appears_at_least_once(self) -> None:
        seen_kinds = {kind for kind, _state in _iter_all_states()}
        self.assertEqual(seen_kinds, {"connection", "content", "interaction"})


if __name__ == "__main__":
    unittest.main()
