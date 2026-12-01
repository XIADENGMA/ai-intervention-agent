"""Code blocks are colored again in every language whose Prism component the page ships.

Version 1.9.2 moved Markdown rendering from the server to the browser. Python-Markdown and Pygments had colored every
language. Prism colored only what the bundled ``prism.min.js`` holds: JavaScript, CSS and HTML. The directory
``static/js/prism-components`` held stock components for fifteen more languages, and nothing loaded them, so a ``python``
or ``bash`` block showed in one color.

``code-highlight.js`` loads a component the first time a block asks for its language, then colors the block again. The
tests run the real ``prism.min.js``, the real ``code-highlight.js`` and the real component files in Node. A fake browser
answers each ``<script>`` that the loader adds, from the files on disk.
"""

from __future__ import annotations

import re
import shutil
from collections.abc import Iterator

import pytest
from flask.testing import FlaskClient

from tests.test_code_highlight_limits import (
    CODE_HIGHLIGHT,
    COMPONENTS,
    MAX_CODE_CHARS,
    REPO_ROOT,
    run_node,
)

pytestmark = pytest.mark.skipif(
    shutil.which("node") is None, reason="node runtime unavailable"
)

BASE = "/static/js/prism-components/"
VERSION = "cafe01"
BROWSER = {
    "base": BASE,
    "currentScript": {"dataset": {"version": VERSION}, "nonce": ""},
}

CORE = {"css", "javascript"}
SUPPORT_ONLY = {"markup-templating"}

SAMPLES = {
    "bash": 'echo "hi" | grep h # note',
    "c": "int main(void) { return 0; }",
    "cpp": "#include <vector>\nstd::vector<int> v{1, 2};",
    "csharp": "public class A { int x = 1; }",
    "diff": "@@ -1 +1 @@\n-old\n+new",
    "docker": "FROM python:3.12\nRUN pip install x",
    "go": 'func main() { fmt.Println("hi") }',
    "ini": "[core]\nkey = value ; note",
    "java": "public class A { int x = 1; }",
    "json": '{"a": [1, true, null]}',
    "jsx": 'const a = <div className="x">{y}</div>;',
    "kotlin": "fun main() { val x: Int = 1 }",
    "lua": "local x = 1 -- note",
    "makefile": "all: build\n\tgo build ./...",
    "markdown": "# title\n**bold** and `code`",
    "nginx": "server { listen 80; }",
    "php": '<?php echo "hi"; ?>',
    "powershell": "Get-ChildItem -Path . # note",
    "python": "def f(x):\n    return x + 1  # note",
    "ruby": "def f(x)\n  x + 1\nend",
    "rust": "fn main() { let x: i32 = 1; }",
    "scss": "$c: red;\na { color: $c; }",
    "shell-session": "$ ls -la\nfile",
    "sql": "SELECT a FROM t WHERE b = 1;",
    "swift": "let x: Int = 1",
    "toml": "[a]\nb = 1",
    "tsx": "const a = <div>{x as string}</div>;",
    "typescript": "const a: number = 1;",
    "yaml": "a: 1\nb:\n  - x",
}


PYTHON = SAMPLES["python"]
BASH = SAMPLES["bash"]

# Names that GitHub accepts in a fence (its Linguist list) and Prism leaves out. The script registers them.
EXTRA_ALIASES = {
    "zsh": "bash",
    "console": "shell-session",
    "jsonc": "json",
    "golang": "go",
    "rs": "rust",
    "pwsh": "powershell",
    "ps1": "powershell",
    "make": "makefile",
    "patch": "diff",
}


def table_rows() -> dict[str, set[str]]:
    source = CODE_HIGHLIGHT.read_text(encoding="utf-8")
    table = source.split("const COMPONENTS = {", 1)[1].split("\n  }\n", 1)[0]
    rows: dict[str, set[str]] = {}
    for name, body in re.findall(r"^\s*'?([\w-]+)'?: \{(.*)\},?$", table, re.M):
        aliases = re.search(r"aliases: \[(.*?)\]", body)
        rows[name] = (
            set(re.findall(r"'([\w-]+)'", aliases.group(1))) if aliases else set()
        )
    return rows


def table_aliases(component: str) -> set[str]:
    rows = table_rows()
    assert component in rows, f"{component} is not in the table of code-highlight.js"
    return rows[component]


def shipped_components() -> list[str]:
    names = sorted(
        path.name[len("prism-") : -len(".min.js")]
        for path in COMPONENTS.glob("prism-*.min.js")
    )
    return [name for name in names if name not in CORE]


def names_of(requests: list[str]) -> list[str]:
    found = [re.search(r"prism-([\w-]+)\.min\.js", url) for url in requests]
    return [match.group(1) for match in found if match]


def one_block(language: str, code: str, **browser: object) -> dict:
    return run_node(
        f"""
        const element = block({code!r}, {language!r});
        Prism.highlightElement(element);
        const before = colored(element);
        await settle();
        report({{
          before,
          after: colored(element),
          html: element.innerHTML,
          requests,
          nonces,
          loadErrors,
        }});
        """,
        browser={**BROWSER, **browser},
    )


def test_a_python_block_is_colored_once_its_component_has_loaded() -> None:
    result = one_block("python", SAMPLES["python"])
    assert result["before"] is False
    assert result["after"] is True
    assert 'class="token keyword"' in result["html"]
    assert result["requests"] == [f"{BASE}prism-python.min.js?v={VERSION}"]
    assert result["loadErrors"] == []


@pytest.mark.parametrize(
    ("alias", "component"),
    [
        ("py", "python"),
        ("sh", "bash"),
        ("shell", "bash"),
        ("yml", "yaml"),
        ("ts", "typescript"),
        ("md", "markdown"),
        ("rb", "ruby"),
        ("webmanifest", "json"),
        ("shellsession", "shell-session"),
        ("sh-session", "shell-session"),
        ("dockerfile", "docker"),
        ("kt", "kotlin"),
        ("kts", "kotlin"),
        ("cs", "csharp"),
        ("dotnet", "csharp"),
    ],
)
def test_an_alias_loads_the_component_of_its_language(
    alias: str, component: str
) -> None:
    result = one_block(alias, SAMPLES[component])
    assert result["after"] is True
    assert names_of(result["requests"])[-1] == component
    assert result["loadErrors"] == []


def test_a_component_loads_once_however_many_blocks_ask_for_it() -> None:
    result = run_node(
        f"""
        const blocks = [];
        for (const language of ['python', 'py', 'python', 'PYTHON', 'py', 'python']) {{
          const element = block({PYTHON!r}, language);
          blocks.push(element);
          Prism.highlightElement(element);
        }}
        await settle();
        report({{ colored: blocks.map(colored), requests }});
        """,
        browser=BROWSER,
    )
    assert result["colored"] == [True] * 6
    assert names_of(result["requests"]) == ["python"]


@pytest.mark.parametrize(
    ("language", "order"),
    [
        ("cpp", ["c", "cpp"]),
        ("shell-session", ["bash", "shell-session"]),
        ("php", ["markup-templating", "php"]),
        ("tsx", ["jsx", "typescript", "tsx"]),
    ],
)
def test_a_component_waits_for_the_one_it_extends(
    language: str, order: list[str]
) -> None:
    result = one_block(language, SAMPLES[language], delay=3)
    assert names_of(result["requests"]) == order
    assert result["loadErrors"] == []
    assert result["after"] is True


@pytest.mark.parametrize(
    "language",
    ["haskell", "text-with-no-component", "__proto__", "constructor", "tostring", "x"],
)
def test_a_language_without_a_component_asks_for_nothing(language: str) -> None:
    result = one_block(language, "plain <b> text")
    assert result["requests"] == []
    assert result["after"] is False
    assert result["html"] == "plain &lt;b> text"


def test_a_block_over_the_limit_asks_for_nothing() -> None:
    result = one_block("python", "x = 1\n" * (MAX_CODE_CHARS // 6 + 1))
    assert result["requests"] == []
    assert result["after"] is False


def test_the_components_url_and_the_nonce_come_from_the_script_tag() -> None:
    result = run_node(
        f"""
        const element = block({PYTHON!r}, 'python');
        Prism.highlightElement(element);
        await settle();
        report({{ colored: colored(element), requests, nonces }});
        """,
        browser={
            "base": "/ext/prism-components/",
            "currentScript": {
                "dataset": {"componentsUrl": "https://panel.test/ext/prism-components"},
                "nonce": "n0nce",
            },
        },
    )
    assert result == {
        "colored": True,
        "requests": ["https://panel.test/ext/prism-components/prism-python.min.js"],
        "nonces": ["n0nce"],
    }


def test_a_script_tag_without_a_nonce_gives_none_to_the_scripts_it_adds() -> None:
    result = one_block("python", PYTHON)
    assert result["nonces"] == [None]


def test_the_script_tells_the_page_that_it_is_in_place() -> None:
    result = run_node(
        "report(Prism.plugins.aiiaCodeHighlight);",
    )
    assert result == {"maxChars": MAX_CODE_CHARS}


def test_a_failed_load_leaves_the_block_plain_and_is_not_tried_again() -> None:
    result = run_node(
        f"""
        const first = block({PYTHON!r}, 'python');
        Prism.highlightElement(first);
        await settle();
        const second = block({PYTHON!r}, 'py');
        Prism.highlightElement(second);
        await settle();
        const other = block({BASH!r}, 'bash');
        Prism.highlightElement(other);
        await settle();
        report({{
          first: colored(first),
          second: colored(second),
          other: colored(other),
          requests: requests.map((url) => url.split('/').pop().split('?')[0]),
        }});
        """,
        browser={**BROWSER, "failing": ["prism-python.min.js"]},
    )
    assert result["first"] is False
    assert result["second"] is False
    assert result["other"] is True
    assert result["requests"] == ["prism-python.min.js", "prism-bash.min.js"]


def test_a_component_that_registers_no_grammar_does_not_loop() -> None:
    result = run_node(
        f"""
        const element = block({PYTHON!r}, 'python');
        Prism.highlightElement(element);
        await settle();
        report({{ colored: colored(element), requests: requests.length }});
        """,
        browser={**BROWSER, "empty": ["prism-python.min.js"]},
    )
    assert result == {"colored": False, "requests": 1}


@pytest.mark.parametrize(("alias", "component"), sorted(EXTRA_ALIASES.items()))
def test_an_alias_that_prism_lacks_is_registered_once_its_component_has_loaded(
    alias: str, component: str
) -> None:
    result = run_node(
        f"""
        const first = block({SAMPLES[component]!r}, {alias!r});
        Prism.highlightElement(first);
        const before = colored(first);
        await settle();
        const second = block({SAMPLES[component]!r}, {alias!r});
        Prism.highlightElement(second);
        report({{
          before,
          first: colored(first),
          second: colored(second),
          shared: Prism.languages[{alias!r}] === Prism.languages[{component!r}],
          requests,
        }});
        """,
        browser=BROWSER,
    )
    assert result["before"] is False
    assert result["first"] is True
    assert result["second"] is True, "the second block needed a second load"
    assert result["shared"] is True
    assert names_of(result["requests"])[-1] == component


def test_the_aliases_of_a_loaded_component_need_no_second_load() -> None:
    result = run_node(
        f"""
        const first = block({BASH!r}, 'bash');
        Prism.highlightElement(first);
        await settle();
        const count = requests.length;
        const second = block({BASH!r}, 'zsh');
        Prism.highlightElement(second);
        report({{ colored: colored(second), loadedAgain: requests.length - count }});
        """,
        browser=BROWSER,
    )
    assert result == {"colored": True, "loadedAgain": 0}


def test_a_component_that_registers_no_grammar_shares_nothing() -> None:
    result = run_node(
        f"""
        const element = block({BASH!r}, 'zsh');
        Prism.highlightElement(element);
        await settle();
        report({{ colored: colored(element), zsh: 'zsh' in Prism.languages }});
        """,
        browser={**BROWSER, "empty": ["prism-bash.min.js"]},
    )
    assert result == {"colored": False, "zsh": False}


def test_the_minified_script_behaves_like_the_source() -> None:
    result = run_node(
        f"""
        const small = block({PYTHON!r}, 'py');
        const large = block('x = 1\\n'.repeat({MAX_CODE_CHARS}), 'python');
        Prism.highlightElement(small);
        Prism.highlightElement(large);
        await settle();
        report({{ small: colored(small), large: colored(large), requests: requests.length }});
        """,
        browser=BROWSER,
        codeHighlight=str(CODE_HIGHLIGHT.with_suffix(".min.js")),
    )
    assert result == {"small": True, "large": False, "requests": 1}


def test_a_block_that_left_the_page_is_not_colored_later() -> None:
    result = run_node(
        f"""
        const element = block({PYTHON!r}, 'python');
        Prism.highlightElement(element);
        element.isConnected = false;
        await settle();
        report({{ colored: colored(element), loaded: Boolean(Prism.languages.python) }});
        """,
        browser=BROWSER,
    )
    assert result == {"colored": False, "loaded": True}


def test_a_page_without_head_still_shows_the_code() -> None:
    result = one_block("python", "x = 1", noHead=True)
    assert result["after"] is False
    assert result["html"] == "x = 1"


def test_without_a_document_the_script_leaves_prism_as_it_is() -> None:
    result = run_node(
        """
        const element = block('x = 1', 'python');
        Prism.highlightElement(element);
        await settle();
        report({ colored: colored(element), html: element.innerHTML });
        """
    )
    assert result == {"colored": False, "html": "x = 1"}


def test_every_shipped_component_is_loaded_by_its_language_and_its_aliases() -> None:
    names = shipped_components()
    assert names, "no component files found"
    for name in names:
        if name in SUPPORT_ONLY:
            continue
        assert name in SAMPLES, f"add a sample for {name} to SAMPLES"
        result = run_node(
            f"""
            const known = new Set(Object.keys(Prism.languages));
            const element = block({SAMPLES[name]!r}, {name!r});
            Prism.highlightElement(element);
            await settle();
            const grammar = Prism.languages[{name!r}];
            const aliases = Object.keys(Prism.languages)
              .filter((key) => !known.has(key) && key !== {name!r} && Prism.languages[key] === grammar);
            report({{ colored: colored(element), requests, loadErrors, aliases }});
            """,
            browser=BROWSER,
        )
        assert result["colored"] is True, name
        assert result["loadErrors"] == [], name
        assert names_of(result["requests"])[-1] == name, name
        assert set(result["aliases"]) == table_aliases(name), (
            f"the aliases of {name} that Prism registers or the script adds differ from its table row"
        )
        for alias in result["aliases"]:
            again = one_block(alias, SAMPLES[name])
            assert again["after"] is True, f"{alias} (alias of {name})"
            assert names_of(again["requests"])[-1] == name, alias


def test_the_table_has_one_row_for_each_component_file_and_no_name_twice() -> None:
    rows = table_rows()
    assert set(rows) == set(shipped_components())
    names = [*rows, *(alias for aliases in rows.values() for alias in aliases)]
    twice = sorted({name for name in names if names.count(name) > 1})
    assert not twice, f"names in two rows of the table: {twice}"


def test_every_extra_alias_has_its_row_in_the_table() -> None:
    for alias, component in EXTRA_ALIASES.items():
        assert alias in table_aliases(component), (alias, component)


def test_the_support_components_are_loaded_by_the_language_that_needs_them() -> None:
    for name in SUPPORT_ONLY:
        users = [
            language
            for language in SAMPLES
            if name in names_of(one_block(language, SAMPLES[language])["requests"])
        ]
        assert users, f"no language loads {name}"


@pytest.mark.parametrize("doc", ["troubleshooting.md", "troubleshooting.zh-CN.md"])
def test_the_docs_list_every_language_that_gets_colors(doc: str) -> None:
    text = (REPO_ROOT / "docs" / doc).read_text(encoding="utf-8")
    entry = text.split("## 25.", 1)[1].split("\n## ", 1)[0]
    missing = sorted(
        name for name in {"js", "css", "html", *SAMPLES} if f"`{name}`" not in entry
    )
    assert not missing, f"{doc} does not name {missing}"


@pytest.fixture(scope="module")
def client() -> Iterator[FlaskClient]:
    from ai_intervention_agent.web_ui import WebFeedbackUI

    ui = WebFeedbackUI(prompt="highlight languages", port=18935)
    ui.app.config["TESTING"] = True
    yield ui.app.test_client()


def test_the_page_tells_the_script_the_version_of_prism(client: FlaskClient) -> None:
    page = client.get("/").get_data(as_text=True)
    tag = re.search(r"<script\b[^>]*/static/js/code-highlight\.js[^>]*>", page, re.S)
    assert tag, "the page does not load code-highlight.js"
    prism = re.search(r'<script\b[^>]*src="/static/js/prism\.min\.js\?v=(\w+)"', page)
    assert prism
    assert f'data-version="{prism.group(1)}"' in tag.group(0)


@pytest.mark.parametrize("name", shipped_components())
def test_the_server_serves_every_component(client: FlaskClient, name: str) -> None:
    response = client.get(f"{BASE}prism-{name}.min.js")
    assert response.status_code == 200
    assert "javascript" in response.headers["Content-Type"]
    response.close()
