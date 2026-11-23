"""Nobody keeps this computer's address from the time the service started.

``ai.local`` stopped working after a Wi-Fi switch because the publisher looked at the network once,
at start, and never again. The same mistake can come back in any place that reads the addresses of
this computer and keeps the answer: a module-level constant, a value stored in ``__init__``, or a
``functools.cache`` on the reader.

Reading the addresses is allowed in four modules. Each asks when it needs the answer:

* ``web_ui_mdns_utils`` defines the readers for mDNS;
* ``web_ui_mdns`` publishes and watches (the watcher asks again every few seconds);
* ``server_config`` suggests a LAN address when the settings page asks for one;
* ``web_ui_security`` checks the ``Host`` of a request against the addresses of this computer, so a
  browser that opens the Web UI by an IP address gets in (the walk through the trusted hosts asks),
  and checks the address of the client against them, so a browser on this computer that opens the
  Web UI by its own address needs no token (``is_network_card_address`` asks for each request).

A new caller fails here on purpose. If it is right to read the addresses there, ask again at the
time of use (or follow the network the way ``watch_network`` does) and add the module to ``MAY_ASK``
with the reason.

The scan reads the source, so it follows ``from x import reader as other`` too. It cannot follow a
reader that is fetched by name at run time (``getattr``); nothing in the code does that.
"""

from __future__ import annotations

import ast
from collections.abc import Iterator
from pathlib import Path
from typing import NamedTuple

SRC = Path(__file__).resolve().parent.parent / "src" / "ai_intervention_agent"

READERS = frozenset(
    {
        "detect_best_publish_ipv4",
        "network_addresses",
        "_list_non_loopback_ipv4",
        "this_computer_hosts",
    }
)
"""The functions that read the addresses of this computer."""

MAY_ASK = {
    "web_ui_mdns_utils.py": "defines the readers; one calls the list, the other wraps it",
    "web_ui_mdns.py": "publishing, and the watcher that asks again every few seconds",
    "server_config.py": "suggest_lan_base_url asks at the time the settings page asks",
    "web_ui_security.py": (
        "TrustedHosts asks at each walk, and is_network_card_address asks for each request "
        "that the token wall has to judge: both for each request that needs it"
    ),
}

CACHE_DECORATORS = frozenset({"cache", "lru_cache", "cached_property"})
"""Decorators that would freeze the answer of a reader."""

READER_DEFINITIONS = {
    "web_ui_mdns_utils.py": (
        "_list_non_loopback_ipv4",
        "detect_best_publish_ipv4",
        "network_addresses",
    ),
    "web_ui_security.py": ("this_computer_hosts",),
}
"""The functions that are readers themselves. A function that only calls one is found by the scan."""


class Call(NamedTuple):
    module: str
    name: str
    line: int
    inside_function: bool


def _aliases(tree: ast.Module) -> dict[str, str]:
    """``from x import network_addresses as na`` makes ``na`` another name for the reader."""
    found: dict[str, str] = {}
    for node in ast.walk(tree):
        if isinstance(node, ast.ImportFrom):
            for alias in node.names:
                if alias.name in READERS and alias.asname:
                    found[alias.asname] = alias.name
    return found


def _called_reader(node: ast.Call, aliases: dict[str, str]) -> str | None:
    func = node.func
    if isinstance(func, ast.Name):
        name = aliases.get(func.id, func.id)
    elif isinstance(func, ast.Attribute):
        name = func.attr
    else:
        return None
    return name if name in READERS else None


class _Finder(ast.NodeVisitor):
    """Collects the calls to a reader and says whether each one runs when the module is imported."""

    def __init__(self, module: str, aliases: dict[str, str]) -> None:
        self.module = module
        self.aliases = aliases
        self.depth = 0
        self.calls: list[Call] = []

    def _enter(self, *inside: ast.AST) -> None:
        self.depth += 1
        try:
            for node in inside:
                self.visit(node)
        finally:
            self.depth -= 1

    def _function(self, node: ast.FunctionDef | ast.AsyncFunctionDef) -> None:
        # Decorators and default values run when the ``def`` runs, which is outside the function.
        for expression in node.decorator_list:
            self.visit(expression)
        for default in [*node.args.defaults, *node.args.kw_defaults]:
            if default is not None:
                self.visit(default)
        self._enter(*node.body)

    def visit_FunctionDef(self, node: ast.FunctionDef) -> None:
        self._function(node)

    def visit_AsyncFunctionDef(self, node: ast.AsyncFunctionDef) -> None:
        self._function(node)

    def visit_Lambda(self, node: ast.Lambda) -> None:
        for default in [*node.args.defaults, *node.args.kw_defaults]:
            if default is not None:
                self.visit(default)
        self._enter(node.body)

    def visit_Call(self, node: ast.Call) -> None:
        name = _called_reader(node, self.aliases)
        if name is not None:
            self.calls.append(Call(self.module, name, node.lineno, self.depth > 0))
        self.generic_visit(node)


def _sources() -> Iterator[tuple[str, ast.Module]]:
    for path in sorted(SRC.rglob("*.py")):
        yield (
            path.relative_to(SRC).as_posix(),
            ast.parse(path.read_text(encoding="utf-8")),
        )


def _find(module: str, tree: ast.Module) -> list[Call]:
    finder = _Finder(module, _aliases(tree))
    finder.visit(tree)
    return finder.calls


def _all_calls() -> list[Call]:
    return [call for module, tree in _sources() for call in _find(module, tree)]


def _cache_decorator(node: ast.FunctionDef | ast.AsyncFunctionDef) -> str | None:
    for decorator in node.decorator_list:
        target = decorator.func if isinstance(decorator, ast.Call) else decorator
        name = (
            target.attr
            if isinstance(target, ast.Attribute)
            else getattr(target, "id", "")
        )
        if name in CACHE_DECORATORS:
            return name
    return None


def test_the_finder_sees_a_call_and_tells_import_time_from_call_time() -> None:
    """The scan has to be able to fail: it must tell the two cases apart."""
    tree = ast.parse(
        "\n".join(
            [
                "KEPT = network_addresses()",
                "def later(x=detect_best_publish_ipv4('0.0.0.0')):",
                "    return _list_non_loopback_ipv4()",
                "class C:",
                "    kept = network_addresses()",
                "    def method(self):",
                "        return lambda: network_addresses()",
                "other = unrelated()",
            ]
        )
    )
    seen = [(c.name, c.line, c.inside_function) for c in _find("sample.py", tree)]
    assert seen == [
        ("network_addresses", 1, False),
        ("detect_best_publish_ipv4", 2, False),
        ("_list_non_loopback_ipv4", 3, True),
        ("network_addresses", 5, False),
        ("network_addresses", 7, True),
    ]


def test_the_finder_follows_an_import_alias_and_a_module_attribute() -> None:
    tree = ast.parse(
        "\n".join(
            [
                "from ai_intervention_agent.web_ui_mdns_utils import network_addresses as na",
                "import ai_intervention_agent.web_ui_mdns_utils as m",
                "A = na()",
                "B = m.detect_best_publish_ipv4('0.0.0.0')",
                "def f():",
                "    return na()",
            ]
        )
    )
    seen = [(c.name, c.line, c.inside_function) for c in _find("sample.py", tree)]
    assert seen == [
        ("network_addresses", 3, False),
        ("detect_best_publish_ipv4", 4, False),
        ("network_addresses", 6, True),
    ]


def test_only_the_listed_modules_read_the_addresses_of_this_computer() -> None:
    callers = sorted({call.module for call in _all_calls()})
    assert callers, (
        "the scan found no reader at all; the names in READERS are out of date"
    )
    unexpected = [module for module in callers if module not in MAY_ASK]
    assert not unexpected, (
        f"{unexpected} read the addresses of this computer. An address kept from start-up is wrong "
        "after a network change (this is why ai.local died). Ask at the time of use, or follow the "
        "network like watch_network does, then add the module to MAY_ASK with the reason."
    )
    gone = [module for module in MAY_ASK if module not in callers]
    assert not gone, f"{gone} no longer read the addresses: remove them from MAY_ASK"


def test_nobody_reads_them_while_a_module_is_imported() -> None:
    at_import = [
        f"{call.module}:{call.line} {call.name}()"
        for call in _all_calls()
        if not call.inside_function
    ]
    assert not at_import, (
        f"read at import time, so the answer is the network of the moment the program started: {at_import}"
    )


def test_no_function_that_reads_the_addresses_is_wrapped_in_a_cache() -> None:
    """A cache keeps the first answer for the rest of the run, which is the same mistake."""
    wrapped: list[str] = []
    defined: set[tuple[str, str]] = set()
    for module, tree in _sources():
        aliases = _aliases(tree)
        for node in ast.walk(tree):
            if not isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef)):
                continue
            is_reader = node.name in READER_DEFINITIONS.get(module, ())
            if is_reader:
                defined.add((module, node.name))
            asks = any(
                isinstance(inner, ast.Call) and _called_reader(inner, aliases)
                for inner in ast.walk(node)
            )
            cache = _cache_decorator(node)
            if (is_reader or asks) and cache:
                wrapped.append(f"{module}:{node.name} @{cache}")
    expected = {
        (module, name) for module, names in READER_DEFINITIONS.items() for name in names
    }
    assert defined == expected, f"readers not found: {sorted(expected - defined)}"
    assert not wrapped, (
        f"a cache keeps the first answer for the rest of the run: {wrapped}"
    )


def test_the_cache_check_sees_a_cache_on_a_caller_and_on_a_reader() -> None:
    tree = ast.parse(
        "\n".join(
            [
                "import functools",
                "@functools.lru_cache(maxsize=1)",
                "def lan():",
                "    return network_addresses()",
                "@cache",
                "def plain():",
                "    return 1",
            ]
        )
    )
    functions = [n for n in ast.walk(tree) if isinstance(n, ast.FunctionDef)]
    assert [(f.name, _cache_decorator(f)) for f in functions] == [
        ("lan", "lru_cache"),
        ("plain", "cache"),
    ]


def test_the_publisher_asks_the_machine_for_each_look_and_keeps_no_copy() -> None:
    """``_mdns_network_now`` is what the watcher and the publisher call; it must not return a stored value."""
    tree = ast.parse((SRC / "web_ui_mdns.py").read_text(encoding="utf-8"))
    method = next(
        node
        for node in ast.walk(tree)
        if isinstance(node, ast.FunctionDef) and node.name == "_mdns_network_now"
    )
    called = {
        _called_reader(node, _aliases(tree))
        for node in ast.walk(method)
        if isinstance(node, ast.Call)
    }
    assert {"network_addresses", "detect_best_publish_ipv4"} <= called
    stored = [
        ast.unparse(node)
        for node in ast.walk(method)
        if isinstance(node, (ast.Assign, ast.AugAssign, ast.AnnAssign))
        and any(
            isinstance(target, ast.Attribute)
            for target in (
                node.targets if isinstance(node, ast.Assign) else [node.target]
            )
        )
    ]
    assert not stored, f"the look keeps a copy on the object: {stored}"


def test_the_host_check_asks_at_each_walk_and_keeps_no_copy() -> None:
    """``TrustedHosts`` is walked for each request. Only the walk reads the addresses, and nothing stores them."""
    tree = ast.parse((SRC / "web_ui_security.py").read_text(encoding="utf-8"))
    aliases = _aliases(tree)
    collection = next(
        node
        for node in ast.walk(tree)
        if isinstance(node, ast.ClassDef) and node.name == "TrustedHosts"
    )
    methods = {
        node.name: node for node in collection.body if isinstance(node, ast.FunctionDef)
    }

    def readers_called(method: ast.FunctionDef) -> list[str]:
        return [
            name
            for node in ast.walk(method)
            if isinstance(node, ast.Call)
            and (name := _called_reader(node, aliases)) is not None
        ]

    assert "this_computer_hosts" in readers_called(methods["__iter__"])
    assert not readers_called(methods["__init__"]), (
        "the constructor reads the addresses, so they would be the ones of the moment the app was built"
    )
    stored = [
        f"{name}: {ast.unparse(node)}"
        for name, method in methods.items()
        if name != "__init__"
        for node in ast.walk(method)
        if isinstance(node, (ast.Assign, ast.AugAssign, ast.AnnAssign))
        and any(
            isinstance(target, ast.Attribute)
            for target in (
                node.targets if isinstance(node, ast.Assign) else [node.target]
            )
        )
    ]
    assert not stored, f"a walk keeps a copy of the addresses on the object: {stored}"
    class_level = [
        ast.unparse(node)
        for node in collection.body
        if isinstance(node, (ast.Assign, ast.AnnAssign))
    ]
    assert not class_level, (
        f"a class attribute would be shared and kept for the whole run: {class_level}"
    )
