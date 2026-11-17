"""``FeedbackImage`` and ``FeedbackResult`` have a single definition.

``feedback_types.py`` holds the TypedDicts. ``shared_types`` re-exports the same
objects. No other package module may define either name. An AST scan and runtime
identity checks enforce this.
"""

from __future__ import annotations

import ast
from pathlib import Path

from ai_intervention_agent import feedback_types, shared_types

PACKAGE = Path(feedback_types.__file__).resolve().parent
NAMES = ("FeedbackImage", "FeedbackResult")


def classes_named(source: str, names: tuple[str, ...] = NAMES) -> list[str]:
    """The top-level classes of ``source`` that carry one of ``names``."""
    return [
        node.name
        for node in ast.parse(source).body
        if isinstance(node, ast.ClassDef) and node.name in names
    ]


def modules_defining(
    root: Path, names: tuple[str, ...] = NAMES
) -> dict[str, list[str]]:
    """``{file relative to root: [class names]}`` for every module under ``root`` that defines one of ``names``."""
    found: dict[str, list[str]] = {}
    for path in sorted(root.rglob("*.py")):
        defined = classes_named(path.read_text(encoding="utf-8"), names)
        if defined:
            found[path.relative_to(root).as_posix()] = defined
    return found


class TestTheTypesAreDefinedOnce:
    def test_shared_types_hands_out_the_objects_of_feedback_types(self) -> None:
        for name in NAMES:
            assert getattr(shared_types, name) is getattr(feedback_types, name), name

    def test_only_feedback_types_defines_them(self) -> None:
        assert modules_defining(PACKAGE) == {"feedback_types.py": list(NAMES)}


class TestTheScannerFindsWhatIsThere:
    def test_classes_named_finds_top_level_definitions_only(self) -> None:
        source = (
            "class FeedbackImage: ...\n"
            "class Other: ...\n"
            "def f():\n"
            "    class FeedbackResult: ...\n"
            "class FeedbackResult(dict): ...\n"
        )
        assert classes_named(source) == ["FeedbackImage", "FeedbackResult"]
        assert classes_named(source, ("Other",)) == ["Other"]
        assert classes_named("x = 1\n") == []

    def test_modules_defining_reaches_sub_packages(self, tmp_path: Path) -> None:
        (tmp_path / "sub" / "deeper").mkdir(parents=True)
        (tmp_path / "top.py").write_text("class FeedbackImage: ...\n", encoding="utf-8")
        (tmp_path / "sub" / "deeper" / "copy.py").write_text(
            "class FeedbackResult(dict): ...\nclass Other: ...\n", encoding="utf-8"
        )
        (tmp_path / "sub" / "clean.py").write_text("x = 1\n", encoding="utf-8")
        assert modules_defining(tmp_path) == {
            "sub/deeper/copy.py": ["FeedbackResult"],
            "top.py": ["FeedbackImage"],
        }
