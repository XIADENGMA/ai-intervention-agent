"""The declared Python dependencies must match the third-party imports of the Python that stays.

``[project].dependencies`` and the ``dev`` group of ``[dependency-groups]`` are what
``uv sync --frozen --all-groups`` installs. An AST scan (including function-local imports) of
``scripts``, ``tests`` and ``tools`` is compared to them. The recorders of ``tools/golden`` are
left out: they import the Python product, which only the oracle tag holds, and they run in the
environment of that tag. So is the client of ``tools/mcp-clients``, which imports the Python SDK
``mcp`` that only that environment holds. Each import needs a dependency unless listed in ``COMES_WITH`` or
optional (``ImportError`` / ``TYPE_CHECKING``). Each declared dependency must be used or
documented on the no-import allowlist. Scanner cases cover dotted imports, ``try``/``except``
optional forms, and dynamic ``import_module`` calls. A ``pytest.importorskip`` call counts as an
import too: a test that skips for a missing package hides itself, and the run stays green.

The Rust cutover removed the Python package that this file scanned, so the scan reads the files that stay. The record is docs/rust-rewrite/cutover/tests-done-a.tsv.
"""

from __future__ import annotations

import ast
import functools
import importlib.metadata
import os
import re
import sys
import tomllib
from dataclasses import dataclass
from pathlib import Path

import pytest
from packaging.requirements import Requirement

REPO = Path(__file__).resolve().parents[1]
PYPROJECT = REPO / "pyproject.toml"
#: The directories of the Python that stays.
SCANNED = ("scripts", "tests", "tools")
#: What the scan leaves out, and why: the recorders import the Python product, which no
#: environment of this repository installs. The MCP client of tools/mcp-clients imports the Python
#: SDK `mcp`, which only the environment of the oracle holds. ty leaves both out for the same reason.
SKIPPED = ("tools/golden", "tools/mcp-clients")
#: The files that say how the tools that no file imports are run.
COMMAND_FILES = ("Makefile", ".github/workflows/test.yml", ".pre-commit-config.yaml")

#: Imported distributions that are not declared themselves, each with the declared one it comes with.
COMES_WITH: dict[str, str] = {
    "packaging": "pytest",
    "pyyaml": "pre-commit",
}

#: Declared dependencies that run without any ``import`` in the scanned files, each with the reason
#: and a phrase that has to stay in ``COMMAND_FILES`` for the reason to be true.
RUNS_WITHOUT_AN_IMPORT: dict[str, tuple[str, str]] = {
    "pre-commit": ("make pre-commit runs the hooks", "pre-commit run --all-files"),
    "pytest-xdist": (
        "CI and make test run the tests on four workers, one file to a worker",
        "-n 4 --dist=loadfile",
    ),
    "ruff": ("CI and make lint check the style of the Python files", "ruff check ."),
    "ty": ("CI and make lint check the types of the Python files", "ty check ."),
}


# --------------------------------------------------------------------------- the scanner


@dataclass(frozen=True)
class Import:
    """One absolute import: the top-level module, where, and whether the package needs it."""

    module: str
    file: str
    required: bool


_MISSING_MODULE_ERRORS = {
    "ImportError",
    "ModuleNotFoundError",
    "Exception",
    "BaseException",
}


def _handler_expects_a_missing_module(handler: ast.ExceptHandler) -> bool:
    if handler.type is None:
        return True
    caught = (
        handler.type.elts if isinstance(handler.type, ast.Tuple) else [handler.type]
    )
    return any(
        isinstance(c, ast.Name) and c.id in _MISSING_MODULE_ERRORS for c in caught
    )


def _is_type_checking(test: ast.expr) -> bool:
    if isinstance(test, ast.Name):
        return test.id == "TYPE_CHECKING"
    return isinstance(test, ast.Attribute) and test.attr == "TYPE_CHECKING"


class _Collector(ast.NodeVisitor):
    def __init__(self, file: str) -> None:
        self.file = file
        self.found: list[Import] = []
        self._optional = 0
        self._typing_only = 0

    def _add(self, dotted: str) -> None:
        if self._typing_only:
            return
        self.found.append(
            Import(dotted.split(".")[0], self.file, required=not self._optional)
        )

    def visit_Import(self, node: ast.Import) -> None:
        for alias in node.names:
            self._add(alias.name)

    def visit_ImportFrom(self, node: ast.ImportFrom) -> None:
        if node.level == 0 and node.module:
            self._add(node.module)

    def visit_If(self, node: ast.If) -> None:
        if not _is_type_checking(node.test):
            self.generic_visit(node)
            return
        self._typing_only += 1
        for statement in node.body:
            self.visit(statement)
        self._typing_only -= 1
        for statement in node.orelse:
            self.visit(statement)

    def visit_Try(self, node: ast.Try | ast.TryStar) -> None:
        guarded = any(_handler_expects_a_missing_module(h) for h in node.handlers)
        self._optional += guarded
        for statement in node.body:
            self.visit(statement)
        self._optional -= guarded
        for part in (*node.handlers, *node.orelse, *node.finalbody):
            self.visit(part)

    visit_TryStar = visit_Try

    def visit_Call(self, node: ast.Call) -> None:
        function = node.func
        name = function.attr if isinstance(function, ast.Attribute) else None
        if isinstance(function, ast.Name):
            name = function.id
        if name in {"import_module", "__import__", "importorskip"} and node.args:
            first = node.args[0]
            if isinstance(first, ast.Constant) and isinstance(first.value, str):
                self._add(first.value)
        self.generic_visit(node)


def scan(source: str, file: str = "<memory>") -> list[Import]:
    collector = _Collector(file)
    collector.visit(ast.parse(source, filename=file))
    return collector.found


def is_skipped(path: Path) -> bool:
    return any(path.is_relative_to(REPO / name) for name in SKIPPED)


def python_files() -> list[Path]:
    """Every Python file that stays: the ``SCANNED`` directories without the ``SKIPPED`` ones."""
    return sorted(
        path
        for top in SCANNED
        for path in (REPO / top).rglob("*.py")
        if not is_skipped(path)
    )


@functools.cache
def own_modules() -> frozenset[str]:
    """The modules of this repository that a file may import by name: the scanned directories, and
    every scanned file by its stem (the tests put ``scripts`` on ``sys.path``, and a script imports
    its neighbour by name)."""
    return frozenset(SCANNED) | {path.stem for path in python_files()}


def third_party(imports: list[Import]) -> list[Import]:
    own = own_modules()
    return [
        i
        for i in imports
        if i.module not in sys.stdlib_module_names and i.module not in own
    ]


@functools.cache
def python_imports() -> list[Import]:
    found: list[Import] = []
    for file in python_files():
        found += scan(file.read_text(encoding="utf-8"), str(file.relative_to(REPO)))
    return third_party(found)


# --------------------------------------------------------------------------- the metadata


def normalise(name: str) -> str:
    """PEP 503: what ``Flask_Cors`` and ``flask-cors`` have in common."""
    return re.sub(r"[-_.]+", "-", name).lower()


def declared(lines: list[str] | None = None) -> dict[str, Requirement]:
    """The requirements of ``[project].dependencies`` and of the ``dev`` group that apply to this
    interpreter."""
    if lines is None:
        data = tomllib.loads(PYPROJECT.read_text(encoding="utf-8"))
        lines = [*data["project"]["dependencies"], *data["dependency-groups"]["dev"]]
    found: dict[str, Requirement] = {}
    for line in lines:
        requirement = Requirement(line)
        if requirement.marker is not None and not requirement.marker.evaluate():
            continue
        found[normalise(requirement.name)] = requirement
    return found


def installed() -> set[str]:
    return {normalise(d.metadata["Name"]) for d in importlib.metadata.distributions()}


def modules_provided_by() -> dict[str, set[str]]:
    """Top-level module -> the distributions that install it."""
    return {
        module: {normalise(d) for d in dists}
        for module, dists in importlib.metadata.packages_distributions().items()
    }


def requirements_of(dist: str) -> set[str]:
    """The packages ``dist`` always installs with it (extras and other platforms left out)."""
    try:
        metadata = importlib.metadata.distribution(dist)
    except importlib.metadata.PackageNotFoundError:
        return set()
    found: set[str] = set()
    for line in metadata.requires or ():
        requirement = Requirement(line)
        if requirement.marker is None or requirement.marker.evaluate({"extra": ""}):
            found.add(normalise(requirement.name))
    return found


def covered_by(declared_dists: set[str]) -> set[str]:
    """Distributions the package may import: the declared ones and what comes with them."""
    return declared_dists | {
        child for child, parent in COMES_WITH.items() if parent in declared_dists
    }


def source_text() -> str:
    return "\n".join(
        (REPO / name).read_text(encoding="utf-8") for name in COMMAND_FILES
    )


def distributions_in_use() -> set[str]:
    owners = modules_provided_by()
    return {d for i in python_imports() for d in owners.get(i.module, set())}


# --------------------------------------------------------------------------- the files that stay


class TestDeclaredDependenciesAgainstImports:
    def test_every_declared_dependency_is_installed(self) -> None:
        """The comparison below reads the installed metadata, so it needs all of them."""
        missing = sorted(set(declared()) - installed())
        assert not missing, (
            f"declared in pyproject.toml but not installed: {missing}; "
            "run `uv sync --frozen --all-groups` (or remove the entry if nothing needs it)"
        )

    def test_the_scan_reads_every_python_file_that_stays(self) -> None:
        walked = sorted(
            Path(root) / name
            for top in SCANNED
            for root, _dirs, names in os.walk(REPO / top)
            for name in names
            if name.endswith(".py") and not is_skipped(Path(root) / name)
        )
        assert python_files() == walked
        assert {f.relative_to(REPO).parts[0] for f in walked} == set(SCANNED)

    def test_the_scan_leaves_out_the_recorders_that_import_the_product(self) -> None:
        for file in python_files():
            assert "golden" not in file.relative_to(REPO).parts, file

    def test_the_files_have_something_to_scan(self) -> None:
        imports = python_imports()
        assert len(imports) > 100
        assert {"pytest", "yaml", "brotli"} <= {i.module for i in imports}

    def test_every_required_import_comes_from_a_declared_dependency(self) -> None:
        owners = modules_provided_by()
        allowed = covered_by(set(declared()))
        problems: list[str] = []
        for imp in python_imports():
            if not imp.required:
                continue
            providers = owners.get(imp.module, set())
            if not providers:
                problems.append(
                    f"{imp.file}: `{imp.module}` is provided by no installed package"
                )
            elif not providers & allowed:
                problems.append(
                    f"{imp.file}: `{imp.module}` ({', '.join(sorted(providers))}) is not "
                    "declared in pyproject.toml"
                )
        assert not problems, "\n".join(sorted(set(problems)))

    def test_every_declared_dependency_is_used(self) -> None:
        in_use = distributions_in_use()
        unused: list[str] = []
        for dist in sorted(declared()):
            comes_with_it = {c for c, parent in COMES_WITH.items() if parent == dist}
            if (
                dist in RUNS_WITHOUT_AN_IMPORT
                or dist in in_use
                or comes_with_it & in_use
            ):
                continue
            unused.append(dist)
        assert not unused, (
            f"declared in pyproject.toml, but no module of it is imported: {unused}.  "
            "Remove the entry (and refresh uv.lock), or add it to RUNS_WITHOUT_AN_IMPORT with "
            "the reason it is needed"
        )

    @pytest.mark.parametrize("child", sorted(COMES_WITH))
    def test_a_package_that_comes_with_another_is_still_needed_and_still_comes_with_it(
        self, child: str
    ) -> None:
        parent = COMES_WITH[child]
        assert parent in declared(), (
            f"{child} comes with {parent}, which is not declared"
        )
        assert child in requirements_of(parent), f"{parent} no longer requires {child}"
        assert child in distributions_in_use(), (
            f"no file that stays imports {child} any more; take it off COMES_WITH"
        )

    @pytest.mark.parametrize("dist", sorted(RUNS_WITHOUT_AN_IMPORT))
    def test_a_package_that_runs_without_an_import_is_declared_and_still_needed(
        self, dist: str
    ) -> None:
        reason, phrase = RUNS_WITHOUT_AN_IMPORT[dist]
        assert dist in declared(), (
            f"{dist} is on the list ({reason}) but is not declared"
        )
        assert dist not in distributions_in_use(), (
            f"{dist} is imported after all; take it off RUNS_WITHOUT_AN_IMPORT"
        )
        assert phrase in source_text(), (
            f"`{phrase}` no longer appears in {', '.join(COMMAND_FILES)}, "
            f"so this is no longer true: {reason}"
        )


# --------------------------------------------------------------------------- the scanner itself


def modules(source: str, *, required: bool | None = None) -> list[str]:
    return [
        i.module for i in scan(source) if required is None or i.required is required
    ]


class TestTheScanner:
    def test_import_forms(self) -> None:
        source = (
            "import a\nimport b.c.d\nimport e.f as g\nfrom h import i\nfrom j.k import l\n"
            "from . import m\nfrom .n import o\nfrom .. import p\n"
        )
        assert modules(source) == ["a", "b", "e", "h", "j"]

    def test_standard_library_and_the_repository_itself_are_not_third_party(
        self,
    ) -> None:
        source = (
            "from __future__ import annotations\nimport os, json\nimport tests.conftest\n"
            "from scripts import bump_version\nimport tests_plan\nimport flask\n"
        )
        assert [i.module for i in third_party(scan(source))] == ["flask"]

    def test_the_removed_package_is_third_party_now(self) -> None:
        source = "import ai_intervention_agent.server\n"
        assert [i.module for i in third_party(scan(source))] == [
            "ai_intervention_agent"
        ]

    def test_an_import_in_a_function_or_a_class_counts(self) -> None:
        source = (
            "def f():\n    import a\n    def g():\n        from b import c\n"
            "class K:\n    import d\n"
        )
        assert modules(source, required=True) == ["a", "b", "d"]

    @pytest.mark.parametrize(
        "handler",
        [
            "except ImportError:",
            "except ModuleNotFoundError:",
            "except (ImportError, OSError):",
            "except (OSError, ModuleNotFoundError) as exc:",
            "except Exception:",
            "except BaseException:",
            "except:",
        ],
    )
    def test_a_try_that_expects_the_module_to_be_missing_makes_the_import_optional(
        self, handler: str
    ) -> None:
        source = f"try:\n    import a\n{handler}\n    a = None\n"
        assert modules(source, required=False) == ["a"]
        assert modules(source, required=True) == []

    @pytest.mark.parametrize(
        "handlers",
        [
            "except ImportError:\n    pass\nexcept ValueError:\n    pass\n",
            "except ValueError:\n    pass\nexcept ImportError:\n    pass\n",
            "except KeyError:\n    pass\nexcept ImportError:\n    pass\nexcept OSError:\n    pass\n",
        ],
    )
    def test_any_handler_may_be_the_one_that_expects_it(self, handlers: str) -> None:
        source = f"try:\n    import a\n{handlers}"
        assert modules(source, required=False) == ["a"]

    def test_except_star_guards_too(self) -> None:
        source = "try:\n    import a\nexcept* ImportError:\n    pass\n"
        assert modules(source, required=False) == ["a"]

    @pytest.mark.parametrize(
        "handler", ["except ValueError:", "except (OSError, KeyError):"]
    )
    def test_a_try_for_another_error_does_not(self, handler: str) -> None:
        source = f"try:\n    import a\n{handler}\n    pass\n"
        assert modules(source, required=True) == ["a"]

    def test_only_the_body_of_the_try_is_optional(self) -> None:
        source = (
            "try:\n    import a\nexcept ImportError:\n    import b\n"
            "else:\n    import c\nfinally:\n    import d\n"
        )
        assert modules(source, required=False) == ["a"]
        assert modules(source, required=True) == ["b", "c", "d"]

    def test_the_guard_ends_with_the_try(self) -> None:
        source = "try:\n    import a\nexcept ImportError:\n    pass\nimport b\n"
        assert modules(source, required=True) == ["b"]

    def test_a_nested_try_does_not_unguard_the_outer_one(self) -> None:
        source = (
            "try:\n    try:\n        import a\n    except ValueError:\n        pass\n"
            "except ImportError:\n    pass\n"
        )
        assert modules(source, required=False) == ["a"]

    @pytest.mark.parametrize(
        "test", ["TYPE_CHECKING", "typing.TYPE_CHECKING", "t.TYPE_CHECKING"]
    )
    def test_type_checking_blocks_need_nothing_installed(self, test: str) -> None:
        source = f"if {test}:\n    import a\nelse:\n    import b\nimport c\n"
        assert modules(source) == ["b", "c"]

    def test_other_conditions_count(self) -> None:
        source = "if sys.platform == 'win32':\n    import a\nelse:\n    import b\n"
        assert modules(source, required=True) == ["a", "b"]

    @pytest.mark.parametrize(
        "call",
        [
            'importlib.import_module("a.b")',
            'import_module("a.b")',
            '__import__("a.b")',
            'pytest.importorskip("a.b")',
            'importorskip("a.b")',
        ],
    )
    def test_import_calls_with_a_literal_name_count(self, call: str) -> None:
        assert modules(f"x = {call}\n") == ["a"]

    def test_import_calls_with_a_computed_name_are_left_alone(self) -> None:
        source = "x = importlib.import_module(name)\ny = __import__(f'a{n}')\n"
        assert modules(source) == []

    def test_a_call_to_something_else_is_not_an_import(self) -> None:
        assert modules('x = load_module("a")\ny = obj.import_modules("b")\n') == []


class TestTheMetadataHelpers:
    @pytest.mark.parametrize(
        ("name", "expected"),
        [
            ("Flask_Cors", "flask-cors"),
            ("flask.cors", "flask-cors"),
            ("zope__interface", "zope-interface"),
            ("PyYAML", "pyyaml"),
        ],
    )
    def test_normalise_follows_pep_503(self, name: str, expected: str) -> None:
        assert normalise(name) == expected

    def test_declared_keeps_the_requirements_that_apply_here(self) -> None:
        lines = [
            "Flask_Cors>=5",
            "only-on-the-moon; sys_platform == 'moon'",
            "ancient; python_version < '3.0'",
            "modern; python_version >= '3.11'",
        ]
        assert sorted(declared(lines)) == ["flask-cors", "modern"]

    def test_a_package_with_its_own_requirements(self) -> None:
        assert {"iniconfig", "packaging", "pluggy"} <= requirements_of("pytest")

    def test_a_package_that_is_not_installed_requires_nothing(self) -> None:
        assert requirements_of("no-such-distribution-r870") == set()

    def test_extras_are_not_part_of_what_comes_along(self) -> None:
        """pytest lists ``hypothesis`` and ``argcomplete`` under its ``dev`` extra only."""
        requirements = requirements_of("pytest")
        assert "hypothesis" not in requirements
        assert "argcomplete" not in requirements

    def test_what_is_covered_is_the_declared_and_what_comes_with_them(self) -> None:
        assert covered_by({"pytest"}) == {"pytest", "packaging"}
        assert covered_by({"pre-commit", "ruff"}) == {"pre-commit", "ruff", "pyyaml"}
        assert covered_by({"ruff"}) == {"ruff"}
