"""``scripts/README.md`` 必须列出目录内每个脚本，且与 Makefile、``test.yml`` 的
``tools`` 作业、周边文档描述一致。

核对：README 链接到的脚本文件存在；"CI jobs" 一段所列脚本真实被 ``tools`` 作业调用，
顺序一致，``make ci`` 调用同一批脚本；``make help`` / workflow 文案与 Makefile recipe
一致；``check_locales.py`` 不被称作 legacy smoke；品牌色、伪 locale、bump_version 等条目的
数字与常量/``--dry-run`` 输出一致。抽检用小样本防止空匹配误过。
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
import yaml

REPO = Path(__file__).resolve().parents[1]
SCRIPTS = REPO / "scripts"
README = SCRIPTS / "README.md"
MAKEFILE = REPO / "Makefile"
TEST_YML = REPO / ".github" / "workflows" / "test.yml"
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


def run_steps(workflow: str, job: str) -> list[str]:
    """The lines of every ``run:`` step of ``job`` in the workflow text, in order."""
    data = yaml.safe_load(workflow)
    lines: list[str] = []
    for step in data["jobs"][job]["steps"]:
        lines += str(step.get("run", "")).splitlines()
    return lines


def scripts_run(lines: list[str]) -> list[str]:
    """The names of the scripts under ``scripts/`` that command lines run, in order."""
    return [name for line in lines for name in re.findall(rf"scripts/({NAME})", line)]


def tools_job_runs(workflow: str | None = None) -> list[str]:
    """The scripts the ``tools`` job of ``test.yml`` runs, in the order it runs them."""
    text = read(TEST_YML) if workflow is None else workflow
    return scripts_run(run_steps(text, "tools"))


def make_ci_runs() -> list[str]:
    """The scripts the ``ci`` recipe of the Makefile runs, in order."""
    _, recipes = parse_makefile(read(MAKEFILE))
    return scripts_run(recipes["ci"])


def ci_jobs_paragraph(text: str) -> str:
    """The part of the README section "CI jobs" that lists what the ``tools`` job runs."""
    body = section(text, "CI jobs")
    return body.split("The other workflows")[0]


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
        assert len(names) >= 28
        assert {
            "check_locales.py",
            "check_i18n_rs_no_cjk.py",
            "rs_source_scan.py",
            "red_team_i18n_runtime.mjs",
        } <= set(names)
        assert len(names_in(read(README))) >= len(names)

    def test_the_scripts_that_served_only_the_python_product_are_gone(self) -> None:
        gone = {
            "ci_gate.py",
            "run_coverage.sh",
            "generate_docs.py",
            "silent_failure_audit.py",
            "perf_e2e_bench.py",
            "perf_gate.py",
            "perf_report.py",
            "manual_test.py",
            "smoke_test_r50.py",
            "test_mcp_client.py",
        }
        assert gone.isdisjoint(script_files())
        assert gone.isdisjoint(names_in(read(README)))


class TestWhatTheToolsJobRuns:
    def test_the_i18n_gates_the_readme_lists_are_run_by_the_tools_job(self) -> None:
        body = section(read(README), "i18n static gates")
        runs = set(tools_job_runs())
        listed = bullets_of(body)
        assert len(listed) >= 8
        not_run = [
            bullet_script(entry)
            for entry in listed
            if "not a gate" not in entry and bullet_script(entry) not in runs
        ]
        assert not_run == [], (
            f"the README lists these as run by the tools job, which does not run them: {not_run}"
        )

    def test_the_modules_in_that_list_are_not_run_by_the_tools_job(self) -> None:
        body = section(read(README), "i18n static gates")
        modules = [
            bullet_script(entry) for entry in bullets_of(body) if "not a gate" in entry
        ]
        assert modules == ["js_source_scan.py", "rs_source_scan.py"]
        assert not set(modules) & set(tools_job_runs())

    def test_the_scripts_the_paragraph_names_are_run_by_the_tools_job(self) -> None:
        paragraph = ci_jobs_paragraph(read(README))
        runs = set(tools_job_runs())
        named = sorted(names_in(paragraph))
        assert len(named) >= 15
        not_run = [name for name in named if name not in runs]
        assert not_run == [], (
            f"the CI jobs paragraph names scripts that the tools job does not run: {not_run}"
        )

    def test_the_tools_job_runs_every_script_the_paragraph_names_and_no_other(
        self,
    ) -> None:
        paragraph = ci_jobs_paragraph(read(README))
        assert set(tools_job_runs()) == names_in(paragraph)

    def test_the_paragraph_gives_them_in_the_order_the_job_runs_them(self) -> None:
        paragraph = ci_jobs_paragraph(read(README))
        runs = tools_job_runs()
        named = sorted(names_in(paragraph))
        assert len(named) >= 15
        by_readme = sorted(named, key=lambda name: first_position(paragraph, name))
        by_code = sorted(named, key=runs.index)
        assert by_readme == by_code, (
            f"the README gives {by_readme}; the tools job runs them as {by_code}"
        )

    def test_make_ci_runs_the_same_scripts_in_the_same_order(self) -> None:
        assert make_ci_runs() == tools_job_runs()

    def test_no_job_runs_a_script_that_is_gone(self) -> None:
        for job in ("fmt", "clippy", "test", "contract", "ui", "tools"):
            runs = scripts_run(run_steps(read(TEST_YML), job))
            assert set(runs) <= set(script_files()), (job, runs)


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
    def test_it_covers_the_manifest_strings_and_the_shared_keys_and_the_tools_job_runs_it(
        self,
    ) -> None:
        calls = called_by_main(CHECK_LOCALES)
        assert {"check_nls_pair", "check_cross_platform_aiia_parity"} <= calls
        runs = tools_job_runs()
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
        given = re.search(r"baseline and the hex\s+baseline are both `(\d+)`", entry)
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
        every = re.search(r"every (\d+)(?:st|nd|rd|th)\s+non-space character", entry)
        assert every, "the README entry no longer says how the text is lengthened"
        assert int(every.group(1)) == pseudo.EXPANSION_EVERY
        assert pseudo.EXPANSION_CHAR in entry
        assert pseudo.PREFIX.strip() in entry, (
            "the README entry no longer names the prefix"
        )
        assert pseudo.SUFFIX.strip() in entry, (
            "the README entry no longer names the suffix"
        )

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
            "[`gate.py`](gate.py) runs scripts/check_x.py and "
            "`tests/test_y.py`, `a/b.py` and web_ui.pyc and run.sh, gate.mjs."
        )
        assert names_in(text) == {"gate.py", "check_x.py", "run.sh", "gate.mjs"}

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
        assert command_words(["uv run python scripts/gate.py --ci"]) == {
            "uv",
            "run",
            "python",
            "scripts/gate.py",
            "gate.py",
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

    def test_the_run_steps_of_a_job_are_read_in_order(self) -> None:
        workflow = (
            "jobs:\n"
            "  other:\n"
            "    steps:\n"
            "      - run: uv run python scripts/z.py\n"
            "  tools:\n"
            "    steps:\n"
            "      - uses: actions/checkout@abc\n"
            "      - run: |\n"
            "          uv run ruff check .\n"
            "          uv run python scripts/a.py --check\n"
            "      - name: node\n"
            "        run: node scripts/c.mjs --quiet\n"
            "      - run: uv run python scripts/b.py\n"
        )
        assert tools_job_runs(workflow) == ["a.py", "c.mjs", "b.py"]

    def test_the_real_texts_are_read_with_something_in_them(self) -> None:
        text = read(README)
        assert len(makefile_table(text)) >= 9
        assert len(names_in(ci_jobs_paragraph(text))) >= 15
        assert len(bullets_of(section(text, "i18n static gates"))) >= 8
        assert "check_nls_pair" in called_by_main(CHECK_LOCALES)
        runs = tools_job_runs()
        assert len(set(runs)) >= 17
        assert runs.index("minify_assets.py") < runs.index("precompress_static.py")
        assert "red_team_i18n_runtime.mjs" in runs
        assert "check_i18n_rs_no_cjk.py" in runs
        assert make_ci_runs()
