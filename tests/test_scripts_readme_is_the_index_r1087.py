"""R1087: ``scripts/README.md`` is the index it says it is, and what it (and the texts around it) say about the gates is true.

The README opens with "One-liner index for every script in this directory" and ends with "Refresh
this file when you add or rename a script so the index never lies".  It named 33 of the 39 files:
the CSS quote guard, the two CHANGELOG checks (inline-code style, freshness), the zh-TW
generator, the silent-failure audit and the TODO audit were missing.  Around that gap, the texts
that describe the gates had drifted from the code they describe:

* ``ci_gate.py`` was "8x i18n parity gates" in the README and in ``make help`` - it runs eleven
  i18n steps, the brand-colour guard, both API-doc checks and the version check besides;
* ``check_locales.py`` was "a minimal smoke ... kept for legacy invocations" (README) and "a
  key-only smoke kept for backward compatibility ... which ``ci_gate.py`` already runs" (the
  workflow pages, both languages).  It is the only check of the VS Code manifest strings
  (``package.nls*.json``, three files since R1073) and of the ``aiia.*`` keys the Web UI and the
  extension share, and ``ci_gate.py`` runs it *and* the parity gate;
* the brand-colour guard was documented (script, README, pre-commit comment) as "baseline 34 +
  9, known debt allowed to stay" - both baselines have been 0 since the R697 theme migration -
  and as a family of three hex colours (the regex has four);
* ``bump_version.py`` was said to bump "README badges" (it writes seven other files);
  ``gen_pseudo_locale.py`` to lengthen text "35 %" (it is 43 %, one ``·`` after every second
  character); ``check_changelog_freshness.py`` to be "called by pre-commit / CI" (CI reaches it
  through a test, pre-commit does not); the CSS quote guard to scan ``static/css/*.css`` (it
  scans two files); ``docs/i18n.md`` to gate "HTML data-i18n coverage >= threshold" (there is no
  threshold: the check allows no CJK text in the template).

What is pinned here (facts, read from the code - not wording):

* every file in ``scripts/`` is named in the README, and every script-looking name it gives (a
  link target or a ``scripts/...`` path) is a file there;
* every script the README lists under "consumed by ``ci_gate.py``" is run by ``ci_gate.py`` (the
  one module in that list says so itself), and the scripts named in the ``ci_gate.py`` entry are
  run by it, in the order the entry gives them;
* no count of "N x i18n gates" in ``make help`` or the README; every row of the README's Makefile
  table is a target whose recipe holds each command word the row gives; every ``make X`` =
  ``command`` line of the workflow pages is a line of the recipe; ``make help`` lists exactly the
  ``.PHONY`` targets (but itself);
* the texts that name ``check_locales.py`` say what it covers (read from the calls ``main()``
  makes) and do not call it legacy, a smoke or key-only;
* the README says the brand-colour baselines are what the constants are, names every hex colour
  the regex scans, and the docstring's "current baseline" says the same; the CSS quote guard's
  README entry names the files it scans, and those files have no bare single quote (so CI sees
  what the pre-commit hook sees);
* the README's "every Nth character" is ``EXPANSION_EVERY`` and names ``EXPANSION_CHAR``; the
  files its ``bump_version.py`` entry names are the files ``bump_version.py --dry-run`` lists.

The scanners are tested on small samples, so that a pin that matches nothing cannot pass unseen.

Pattern: A (documentation vs. repository facts) + cross-file.
"""

from __future__ import annotations

import ast
import importlib.util
import re
import subprocess
import sys
from pathlib import Path
from types import ModuleType

import pytest

REPO = Path(__file__).resolve().parents[1]
SCRIPTS = REPO / "scripts"
README = SCRIPTS / "README.md"
MAKEFILE = REPO / "Makefile"
CI_GATE = SCRIPTS / "ci_gate.py"
CHECK_LOCALES = SCRIPTS / "check_locales.py"
WORKFLOW_PAGES = (REPO / "docs" / "workflow.md", REPO / "docs" / "workflow.zh-CN.md")

SCRIPT_SUFFIXES = {".py", ".mjs", ".sh"}
NAME = r"[A-Za-z0-9_]+\.(?:py|mjs|sh)"

#: What a text must not call ``check_locales.py`` while it is run by ``ci_gate.py`` and covers
#: files the parity gate does not (the words the false statements used).
RETIRED_WORDS = (
    "legacy",
    "smoke",
    "key-only",
    "backward compat",
    "旧的",
    "平铺",
    "保留兼容",
)


# --------------------------------------------------------------------------- the scanners


def read(path: Path) -> str:
    return path.read_text(encoding="utf-8")


def load_script(name: str) -> ModuleType:
    spec = importlib.util.spec_from_file_location(
        f"r1087_{name}", SCRIPTS / f"{name}.py"
    )
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def script_files() -> list[str]:
    return sorted(
        p.name for p in SCRIPTS.iterdir() if p.is_file() and p.suffix in SCRIPT_SUFFIXES
    )


def names_in(text: str) -> set[str]:
    """Script-looking names: a bare one (``foo.py``) or one under ``scripts/``.

    A path into another folder (``tests/test_foo.py``) is not a script of this folder.
    """
    found = set(re.findall(rf"(?<![\w/.-])({NAME})(?![\w])", text))
    return found | set(re.findall(rf"scripts/({NAME})(?![\w])", text))


def first_position(text: str, name: str) -> int:
    match = re.search(rf"(?<![\w/.-]){re.escape(name)}(?![\w])", text)
    return -1 if match is None else match.start()


def bullet(text: str, script: str) -> str:
    """The README bullet that starts ``- [`script`](...)``, up to the next bullet or blank line."""
    lines = text.splitlines()
    start = next(
        i for i, line in enumerate(lines) if line.startswith(f"- [`{script}`]")
    )
    out = [lines[start]]
    for line in lines[start + 1 :]:
        if not line.strip() or line.startswith(("- ", "#")):
            break
        out.append(line)
    return "\n".join(out)


def bullet_script(entry: str) -> str:
    """The script a README bullet is about (the name in its ``- [`name`](...)`` link)."""
    link = re.match(rf"- \[`({NAME})`\]", entry)
    assert link, entry
    return link.group(1)


def section(text: str, heading: str) -> str:
    """The body of the ``## heading...`` section, up to the next ``## `` heading."""
    match = re.search(
        rf"^## {re.escape(heading)}[^\n]*\n(.*?)(?=^## |\Z)", text, re.M | re.S
    )
    assert match, f"no section '## {heading}'"
    return match.group(1)


def bullets_of(body: str) -> list[str]:
    """The ``- `` bullets of a section body (continuation lines joined to their bullet)."""
    out: list[str] = []
    for line in body.splitlines():
        if line.startswith("- "):
            out.append(line)
        elif out and line.strip() and not line.startswith("#"):
            out[-1] += "\n" + line
    return out


def parse_makefile(text: str) -> tuple[set[str], dict[str, list[str]]]:
    """(the ``.PHONY`` targets, target -> its recipe lines without the tab and the ``@``)."""
    phony_match = re.search(r"^\.PHONY:\s*(.*)$", text, re.M)
    phony = set(phony_match.group(1).split()) if phony_match else set()
    recipes: dict[str, list[str]] = {}
    current: str | None = None
    for line in text.splitlines():
        if line.startswith("\t"):
            if current is not None:
                recipes[current].append(line.strip().lstrip("@").strip())
            continue
        target = re.match(r"^([A-Za-z0-9_-]+):(?!=)", line)
        if target:
            current = target.group(1)
            recipes[current] = []
        elif line.strip() and not line.startswith("#"):
            current = None
    return phony, recipes


def command_words(lines: list[str]) -> set[str]:
    """The words of some command lines, a path also by its last segment."""
    words: set[str] = set()
    for line in lines:
        for word in line.split():
            words.add(word)
            words.add(word.rsplit("/", 1)[-1])
    return words


def makefile_table(text: str) -> list[tuple[str, list[str]]]:
    """The rows ``| `make X` | ... |`` of the README: the target and the backticked parts."""
    rows = re.findall(r"^\|\s*`make ([a-z-]+)`\s*\|\s*(.*?)\s*\|\s*$", text, re.M)
    return [(target, re.findall(r"`([^`]+)`", cell)) for target, cell in rows]


def make_equivalents(text: str) -> list[tuple[str, str]]:
    """The ```make X` ≡ `command` `` pairs of a workflow page."""
    return re.findall(r"`make ([a-z-]+)`\s*≡\s*`([^`]+)`", text)


class _RunCalls(ast.NodeVisitor):
    """The ``_run(...)`` calls of ``_main_impl`` in source order, as the script names they run."""

    def __init__(self, tree: ast.Module) -> None:
        self.functions = {
            node.name: node for node in tree.body if isinstance(node, ast.FunctionDef)
        }
        self.assigned: dict[str, list[str]] = {}
        self.runs: list[str] = []

    @staticmethod
    def strings(node: ast.AST) -> list[str]:
        return [
            part.value
            for part in ast.walk(node)
            if isinstance(part, ast.Constant) and isinstance(part.value, str)
        ]

    def scripts(self, strings: list[str]) -> list[str]:
        return [
            match.group(1)
            for text in strings
            for match in [re.fullmatch(rf"scripts/({NAME})", text)]
            if match
        ]

    def visit_Assign(self, node: ast.Assign) -> None:
        for target in node.targets:
            if not isinstance(target, ast.Name):
                continue
            if isinstance(node.value, ast.List):
                self.assigned[target.id] = self.strings(node.value)
            elif isinstance(node.value, ast.Call) and isinstance(
                node.value.func, ast.Name
            ):
                function = self.functions.get(node.value.func.id)
                if function is not None:
                    self.assigned[target.id] = self.strings(function)
        self.generic_visit(node)

    def visit_Call(self, node: ast.Call) -> None:
        if isinstance(node.func, ast.Name) and node.func.id == "_run" and node.args:
            first = node.args[0]
            if isinstance(first, ast.Name):
                strings = self.assigned.get(first.id, [])
            else:
                strings = self.strings(first)
            self.runs += self.scripts(strings)
        self.generic_visit(node)


def ci_gate_runs(source: str | None = None) -> list[str]:
    """The scripts ``ci_gate.py`` runs, in the order it runs them (a command held in a variable is
    looked up where it is assigned, one built by a helper function in that function)."""
    tree = ast.parse(read(CI_GATE) if source is None else source)
    visitor = _RunCalls(tree)
    visitor.visit(visitor.functions["_main_impl"])
    return visitor.runs


def called_by_main(path: Path) -> set[str]:
    tree = ast.parse(read(path))
    main = next(
        node
        for node in tree.body
        if isinstance(node, ast.FunctionDef) and node.name == "main"
    )
    return {
        node.func.id
        for node in ast.walk(main)
        if isinstance(node, ast.Call) and isinstance(node.func, ast.Name)
    }


def lines_naming(text: str, needle: str) -> list[str]:
    return [line for line in text.splitlines() if needle in line]


# --------------------------------------------------------------------------- the index


class TestEveryScriptIsInTheIndex:
    def test_every_file_in_scripts_is_named(self) -> None:
        text = read(README)
        missing = [name for name in script_files() if name not in names_in(text)]
        assert missing == [], (
            f"scripts/README.md is the index of every script here; it does not name {missing}"
        )

    def test_every_script_the_readme_names_is_a_file(self) -> None:
        named = names_in(read(README))
        gone = sorted(named - set(script_files()))
        assert gone == [], f"scripts/README.md names scripts that are not there: {gone}"

    def test_the_index_is_a_real_index(self) -> None:
        names = script_files()
        assert len(names) >= 30
        assert {"ci_gate.py", "check_locales.py", "run_coverage.sh"} <= set(names)
        assert "red_team_i18n_runtime.mjs" in names
        assert len(names_in(read(README))) >= len(names)


class TestWhatCiGateRuns:
    def test_the_i18n_gates_the_readme_lists_are_run_by_ci_gate(self) -> None:
        body = section(read(README), "i18n static gates")
        runs = set(ci_gate_runs())
        listed = bullets_of(body)
        assert len(listed) >= 8
        not_run = [
            bullet_script(entry)
            for entry in listed
            if "not a gate" not in entry and bullet_script(entry) not in runs
        ]
        assert not_run == [], (
            f"the README lists these as consumed by ci_gate.py, which does not run them: {not_run}"
        )

    def test_the_one_module_in_that_list_is_not_run_by_ci_gate(self) -> None:
        body = section(read(README), "i18n static gates")
        modules = [
            bullet_script(entry) for entry in bullets_of(body) if "not a gate" in entry
        ]
        assert modules == ["js_source_scan.py"]
        assert modules[0] not in ci_gate_runs()

    def test_the_scripts_the_entry_names_are_run_by_ci_gate(self) -> None:
        entry = bullet(read(README), "ci_gate.py")
        runs = set(ci_gate_runs())
        named = sorted(names_in(entry) - {"ci_gate.py"})
        assert len(named) >= 7
        not_run = [name for name in named if name not in runs]
        assert not_run == [], (
            f"the ci_gate.py entry names scripts that ci_gate.py does not run: {not_run}"
        )

    def test_the_entry_gives_them_in_the_order_ci_gate_runs_them(self) -> None:
        entry = bullet(read(README), "ci_gate.py")
        runs = ci_gate_runs()
        named = sorted(names_in(entry) - {"ci_gate.py"})
        assert len(named) >= 7
        by_readme = sorted(named, key=lambda name: first_position(entry, name))
        by_code = sorted(named, key=runs.index)
        assert by_readme == by_code, (
            f"the README gives {by_readme}; ci_gate.py runs them as {by_code}"
        )


# --------------------------------------------------------------------------- the Makefile


class TestTheMakefileIsWhatTheTextsSay:
    def test_no_count_of_i18n_gates_in_make_help_or_the_readme(self) -> None:
        for path in (MAKEFILE, README):
            counted = re.findall(r"\b\d+\s*[x×]\s*i18n", read(path), re.I)
            assert counted == [], (
                f"{path.name} counts the i18n gates ({counted}); the count is what rotted"
            )

    def test_each_readme_row_is_a_target_whose_recipe_has_its_commands(self) -> None:
        phony, recipes = parse_makefile(read(MAKEFILE))
        rows = makefile_table(read(README))
        assert len(rows) >= 9
        wrong: list[str] = []
        for target, parts in rows:
            if target not in phony or target not in recipes:
                wrong.append(f"make {target} is not a target")
                continue
            if target in {"clean", "help"}:
                continue
            words = command_words(recipes[target])
            for part in parts:
                missing = [w for w in part.split() if w not in words]
                if missing:
                    wrong.append(
                        f"make {target}: `{part}` has {missing}, recipe differs"
                    )
        assert wrong == []

    def test_the_workflow_pages_give_the_recipes(self) -> None:
        _, recipes = parse_makefile(read(MAKEFILE))
        wrong: list[str] = []
        for page in WORKFLOW_PAGES:
            pairs = make_equivalents(read(page))
            assert len(pairs) >= 3, page.name
            for target, command in pairs:
                if command not in recipes.get(target, []):
                    wrong.append(
                        f"{page.name}: make {target} = `{command}`; recipe {recipes.get(target)}"
                    )
        assert wrong == []

    def test_make_help_lists_exactly_the_phony_targets_but_itself(self) -> None:
        phony, recipes = parse_makefile(read(MAKEFILE))
        listed = set(re.findall(r"make ([a-z-]+)", " ".join(recipes["help"])))
        assert listed == phony - {"help"}


# --------------------------------------------------------------------------- check_locales.py


class TestCheckLocalesIsDescribedByWhatItDoes:
    def test_it_covers_the_manifest_strings_and_the_shared_keys_and_ci_gate_runs_it(
        self,
    ) -> None:
        calls = called_by_main(CHECK_LOCALES)
        assert {"check_nls_pair", "check_cross_platform_aiia_parity"} <= calls
        runs = ci_gate_runs()
        assert "check_locales.py" in runs
        assert "check_i18n_locale_parity.py" in runs

    @pytest.mark.parametrize(
        "where",
        ["readme", "workflow", "workflow-zh-CN"],
    )
    def test_the_texts_say_what_it_covers_and_do_not_call_it_a_smoke(
        self, where: str
    ) -> None:
        if where == "readme":
            texts = [bullet(read(README), "check_locales.py")]
        else:
            page = WORKFLOW_PAGES[0 if where == "workflow" else 1]
            texts = lines_naming(read(page), "check_locales.py")
        assert texts, where
        for text in texts:
            assert "package.nls" in text, (where, text)
            assert "aiia" in text, (where, text)
            lowered = text.lower()
            used = [word for word in RETIRED_WORDS if word in lowered]
            assert used == [], (where, used, text)

    def test_the_i18n_page_lists_the_gate_that_checks_the_manifest_strings(
        self,
    ) -> None:
        rows = lines_naming(read(REPO / "docs" / "i18n.md"), "check_locales.py")
        assert rows
        assert any("package.nls" in row or "manifest" in row for row in rows)

    def test_the_i18n_page_does_not_gate_on_a_threshold_that_does_not_exist(
        self,
    ) -> None:
        script = read(SCRIPTS / "check_i18n_html_coverage.py")
        assert "threshold" not in script.lower()
        assert "add_argument" not in script
        rows = lines_naming(
            read(REPO / "docs" / "i18n.md"), "check_i18n_html_coverage.py"
        )
        assert rows
        assert all("threshold" not in row.lower() for row in rows)
        assert all("CJK" in row for row in rows)


# --------------------------------------------------------------------------- the guards


class TestTheBrandColourGuardIsDescribedByItsConstants:
    def test_the_baselines_the_readme_gives_are_the_constants(self) -> None:
        guard = load_script("check_brand_color_consistency")
        entry = bullet(read(README), "check_brand_color_consistency.py")
        given = re.search(r"baselines have been `(\d+)`", entry)
        assert given, "the README entry no longer says what the baselines are"
        assert guard.DEFAULT_BASELINE == guard.DEFAULT_HEX_BASELINE
        assert int(given.group(1)) == guard.DEFAULT_BASELINE

    def test_the_docstring_gives_the_same_current_baselines(self) -> None:
        guard = load_script("check_brand_color_consistency")
        doc = guard.__doc__ or ""
        given = re.search(r"当前 baseline 是 ``(\d+) \(rgba decimal\) \+ (\d+) \(", doc)
        assert given, "the docstring no longer says what the current baselines are"
        assert (int(given.group(1)), int(given.group(2))) == (
            guard.DEFAULT_BASELINE,
            guard.DEFAULT_HEX_BASELINE,
        )

    def test_the_readme_names_every_hex_colour_the_regex_scans(self) -> None:
        guard = load_script("check_brand_color_consistency")
        scanned = set(re.findall(r"[0-9a-f]{6}", guard._IOS_BLUE_HEX_RE.pattern, re.I))
        assert len(scanned) >= 4
        entry = bullet(read(README), "check_brand_color_consistency.py").lower()
        doc = (guard.__doc__ or "").lower()
        for colour in scanned:
            assert f"#{colour}" in entry, colour
            assert f"#{colour}" in doc, colour


class TestTheCssQuoteGuardIsDescribedByItsTargets:
    def test_the_readme_names_the_files_it_scans_and_not_the_vendor_one(self) -> None:
        guard = load_script("check_css_quote_consistency")
        entry = bullet(read(README), "check_css_quote_consistency.py")
        targets = [Path(target).name for target in guard.DEFAULT_TARGETS]
        assert len(targets) >= 2
        for name in targets:
            assert name in entry, name
        assert "prism.css" not in targets
        assert "prism.css" in entry

    def test_the_files_it_scans_have_no_bare_single_quote(self) -> None:
        guard = load_script("check_css_quote_consistency")
        paths = [REPO / target for target in guard.DEFAULT_TARGETS]
        assert all(path.is_file() for path in paths)
        total, per_file = guard.scan_files(paths)
        assert total == guard.DEFAULT_BASELINE, per_file


class TestTheGeneratorsAreDescribedByTheirCode:
    def test_the_pseudo_locale_entry_gives_the_real_expansion(self) -> None:
        pseudo = load_script("gen_pseudo_locale")
        entry = bullet(read(README), "gen_pseudo_locale.py")
        every = re.search(
            r"after every (\d+)(?:st|nd|rd|th) non-space character", entry
        )
        assert every, "the README entry no longer says how the text is lengthened"
        assert int(every.group(1)) == pseudo.EXPANSION_EVERY
        assert pseudo.EXPANSION_CHAR in entry

    def test_the_bump_version_entry_names_the_files_it_writes(self) -> None:
        done = subprocess.run(
            [sys.executable, str(SCRIPTS / "bump_version.py"), "--dry-run", "99.0.0"],
            cwd=REPO,
            capture_output=True,
            text=True,
            timeout=60,
            check=False,
        )
        assert done.returncode == 0, done.stderr
        written = {
            line[2:].split("  (")[0].strip()
            for line in done.stdout.splitlines()
            if line.startswith("- ")
        }
        assert len(written) >= 5
        entry = bullet(read(README), "bump_version.py")
        named = {
            token
            for token in re.findall(r"`([^`]+)`", entry)
            if not token.startswith("--") and token not in script_files()
        }
        assert named == written


# --------------------------------------------------------------------------- the scanners


class TestTheScannersTellTheDifference:
    def test_names_in_takes_bare_names_and_scripts_paths_but_not_other_folders(
        self,
    ) -> None:
        text = (
            "[`ci_gate.py`](ci_gate.py) runs scripts/check_x.py and "
            "`tests/test_y.py`, `a/b.py` and web_ui.pyc and run.sh, gate.mjs."
        )
        assert names_in(text) == {"ci_gate.py", "check_x.py", "run.sh", "gate.mjs"}

    def test_first_position_matches_whole_names_only(self) -> None:
        assert first_position("a my_gate.py b gate.py", "gate.py") == 15
        assert first_position("tests/gate.py", "gate.py") == -1

    def test_bullet_stops_at_the_next_bullet_or_a_blank_line(self) -> None:
        text = "- [`a.py`](a.py) — one\n  more\n- [`b.py`](b.py) — two\n\nafter\n"
        assert bullet(text, "a.py") == "- [`a.py`](a.py) — one\n  more"
        assert bullet(text, "b.py") == "- [`b.py`](b.py) — two"

    def test_section_and_bullets_of(self) -> None:
        text = "## One\n- x\n  cont\n- y\n## Two (q)\n- z\n"
        assert section(text, "One") == "- x\n  cont\n- y\n"
        assert bullets_of(section(text, "One")) == ["- x\n  cont", "- y"]
        assert section(text, "Two") == "- z\n"

    def test_parse_makefile_reads_targets_recipes_and_phony(self) -> None:
        text = (
            ".PHONY: help a b\n.DEFAULT_GOAL := help\n\n# note\n"
            'help:\n\t@echo "  make a   one"\n\t@echo "  make b   two"\n'
            "a:\n\tuv run x --y\n\n# c\nb:\n\tuv run z\n"
        )
        phony, recipes = parse_makefile(text)
        assert phony == {"help", "a", "b"}
        assert recipes == {
            "help": ['echo "  make a   one"', 'echo "  make b   two"'],
            "a": ["uv run x --y"],
            "b": ["uv run z"],
        }

    def test_command_words_keep_a_path_and_its_last_segment(self) -> None:
        assert command_words(["uv run python scripts/ci_gate.py --ci"]) == {
            "uv",
            "run",
            "python",
            "scripts/ci_gate.py",
            "ci_gate.py",
            "--ci",
        }

    def test_the_makefile_table_and_the_equivalents_are_read(self) -> None:
        table = "| `make ci` | `uv run x` + `--y` |\n| text | `make no` |\n"
        assert makefile_table(table) == [("ci", ["uv run x", "--y"])]
        page = "- `make ci` ≡ `uv run a`\n- `make b-c` ≡ `uv run d --e`\n"
        assert make_equivalents(page) == [("ci", "uv run a"), ("b-c", "uv run d --e")]

    def test_a_row_whose_recipe_lacks_a_word_is_found(self) -> None:
        _, recipes = parse_makefile(".PHONY: ci\nci:\n\tuv run python scripts/g.py\n")
        words = command_words(recipes["ci"])
        assert "g.py" in words
        assert "--with-coverage" not in words

    def test_ci_gate_runs_follow_the_source_through_variables_and_helpers(self) -> None:
        source = (
            "def _helper(v):\n"
            '    return ["node", "scripts/c.mjs"]\n\n'
            "def _main_impl(argv):\n"
            '    cmd = ["uv", "run", "python", "scripts/b.py"]\n'
            '    unused = ["scripts/z.py"]\n'
            '    _run(["uv", "run", "python", "scripts/a.py", "--check"])\n'
            '    node_cmd = _helper("x")\n'
            "    _run(cmd)\n"
            "    _run(node_cmd)\n"
            '    _run(["ruff", "check"])\n'
        )
        assert ci_gate_runs(source) == ["a.py", "b.py", "c.mjs"]

    def test_the_real_texts_are_read_with_something_in_them(self) -> None:
        text = read(README)
        assert len(makefile_table(text)) >= 9
        assert "ci_gate.py" in names_in(bullet(text, "ci_gate.py"))
        assert len(bullets_of(section(text, "i18n static gates"))) >= 8
        assert "check_nls_pair" in called_by_main(CHECK_LOCALES)
        runs = ci_gate_runs()
        assert len(set(runs)) >= 17
        assert runs.index("minify_assets.py") < runs.index("precompress_static.py")
        assert "red_team_i18n_runtime.mjs" in runs
