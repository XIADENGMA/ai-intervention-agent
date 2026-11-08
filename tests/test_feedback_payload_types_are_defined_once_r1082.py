"""R1082: the feedback payload types (``FeedbackImage``, ``FeedbackResult``) are defined in one place.

Why this exists
---------------
``feedback_types.py`` (standard library only, so that the Web UI hot paths can import it without pulling in
Pydantic) and ``shared_types.py`` (the Pydantic section models of ``config.toml``) each defined a
``FeedbackImage`` and a ``FeedbackResult`` ``TypedDict`` with the same fields.  Only the first pair was
imported by anything (``web_ui``, the feedback routes, a test); the pair in ``shared_types`` had been left behind
when ``feedback_types`` was split off, and the generated API page of ``shared_types`` presented it as the contract
of ``/api/feedback``.  Two definitions of one payload drift: a field added to the one that is used leaves the
documented one stale, and nothing notices, because the type checker only sees the one a module imports.

What this module pins
---------------------
* ``shared_types.FeedbackImage`` / ``FeedbackResult`` (still importable from there, for code that took them from
  that module) are the very objects of ``feedback_types``: a second definition cannot come back without breaking
  the identity;
* no module of the package, in a sub-package or not, defines a class with either name except ``feedback_types``;
* the helper that reads the source is checked on synthetic input.

The direction of the re-export (``shared_types`` takes the types from ``feedback_types``, never the other way
round, so that ``web_ui`` stays free of Pydantic) is pinned by ``test_web_ui_cold_start_lazy_imports.py``.

Pattern: A (AST scan of the package) + runtime (the identity).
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
