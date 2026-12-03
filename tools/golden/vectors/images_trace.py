"""A pytest plugin that records what the tests of `local_images` ask of it and what it answers.

`images_local_calls.py` runs a test file of the local images with this plugin, so that the inputs
of the vector are the ones the tests used, read from the calls and not copied by hand. The plugin
wraps the functions that a test calls on the module. A call that a test makes is recorded with its
arguments, the files under the folder of the test, and the answer or the error.

What the plugin changes so that a recorded case does not depend on the machine:

- `tmp_path` is a fresh short folder in `/tmp`, so that the placeholder of a refused reference,
  which shows 120 characters of it at most, reads the same under any root. `AIIA_IMAGES_PAD` puts
  a folder of that many letters under it, and the recorder runs twice to see that it makes no
  difference.
- The temporary folder, the home and the working directory are folders of their own in `/tmp`.

A path that lies below one of these folders is written with a token: `<root>`, `<temp>`, `<cwd>`
and `<home>`, and `<slashtmp>` for the real path of `/tmp`. The longest folder is replaced first.

A test that uses `monkeypatch` is marked `seam`. It changes the module or the system under the
call, so its calls cannot be replayed on another implementation. Its calls are recorded for
reading and the Rust test names the test that holds the same rule.

Environment: `AIIA_IMAGES_TRACE` is the file that gets the record.
"""

from __future__ import annotations

import base64
import contextlib
import functools
import hashlib
import inspect
import json
import os
import shutil
import stat
import tempfile
import threading
from collections.abc import Callable, Iterator
from pathlib import Path
from typing import Any

import pytest

from ai_intervention_agent import local_images as li

OUT = Path(os.environ["AIIA_IMAGES_TRACE"])
PAD = int(os.environ.get("AIIA_IMAGES_PAD", "0"))

# The names that a test reaches through the module.
TRACED = (
    "sniff_image_mime",
    "image_url",
    "normalize_image_dirs",
    "resolve_allowed_dirs",
    "file_uri_to_path",
    "prepare_prompt_images",
    "encode_prompt_images",
    "parse_prompt_images",
    "has_image_candidates",
    "_is_inside",
    "_read_image",
    "_code_ranges",
)

Json = Any


class Recorder:
    """The record of the session and the folders of the case that runs."""

    def __init__(self) -> None:
        self.cases: dict[str, dict[str, Any]] = {}
        self.current: dict[str, Any] | None = None
        self.root: Path | None = None
        self.places: dict[str, Path] = {}
        self.local = threading.local()
        self.lock = threading.Lock()

    def tokens(self) -> list[tuple[str, str]]:
        found = {str(path): f"<{name}>" for name, path in self.places.items()}
        if self.root is not None:
            found[str(self.root)] = "<root>"
        return sorted(found.items(), key=lambda item: -len(item[0]))

    def tokenize(self, text: str) -> str:
        for real, token in self.tokens():
            text = text.replace(real, token)
        return text


RECORDER = Recorder()


def parts_of(data: bytes) -> list[Json]:
    """Bytes as parts: base64 text, or `["fill", byte, count]` for a long run of one byte."""
    out: list[Json] = []
    start = 0
    while start < len(data):
        run = 1
        while start + run < len(data) and data[start + run] == data[start]:
            run += 1
        if run >= 64:
            out.append(["fill", data[start], run])
            start += run
            continue
        end = start + run
        while end < len(data):
            run = 1
            while end + run < len(data) and data[end + run] == data[end]:
                run += 1
            if run >= 64:
                break
            end += run
        out.append(base64.b64encode(data[start:end]).decode("ascii"))
        start = end
    return out


def snapshot(root: Path) -> dict[str, Any]:
    """The folders, files, links, pipes and locked files under `root`, as the Rust tests build them."""
    spec: dict[str, Any] = {
        "dirs": [],
        "files": {},
        "links": {},
        "fifos": [],
        "locked": [],
    }
    for here, dirnames, filenames in os.walk(root, followlinks=False):
        for name in sorted([*dirnames, *filenames]):
            path = Path(here) / name
            rel = str(path.relative_to(root))
            info = path.lstat()
            if stat.S_ISLNK(info.st_mode):
                spec["links"][rel] = RECORDER.tokenize(os.readlink(path))
            elif stat.S_ISDIR(info.st_mode):
                spec["dirs"].append(rel)
            elif stat.S_ISFIFO(info.st_mode):
                spec["fifos"].append(rel)
            elif stat.S_ISREG(info.st_mode):
                if stat.S_IMODE(info.st_mode) == 0:
                    spec["locked"].append(rel)
                    path.chmod(0o600)
                    try:
                        data = path.read_bytes()
                    finally:
                        path.chmod(0)
                else:
                    data = path.read_bytes()
                spec["files"][rel] = parts_of(data)
            else:
                raise AssertionError(
                    f"{rel}: a kind of file that the plugin does not record"
                )
    spec["dirs"].sort()
    return spec


LONG = 4096


def runs_of(text: str) -> list[list[Json]]:
    """A long text as `[piece, count]` runs: every piece repeated `count` times is the text.

    A run is a piece of up to 2048 characters that repeats at least four times in a row. What lies
    between runs is kept as pieces of count one.
    """
    out: list[list[Json]] = []
    loose: list[str] = []
    index = 0
    while index < len(text):
        found = 0
        for size in range(1, min(2048, (len(text) - index) // 4) + 1):
            piece = text[index : index + size]
            if text.startswith(piece * 4, index):
                found = size
                break
        if not found:
            loose.append(text[index])
            index += 1
            continue
        piece = text[index : index + found]
        count = 4
        while text.startswith(piece, index + count * found):
            count += 1
        if loose:
            out.append(["".join(loose), 1])
            loose = []
        out.append([piece, count])
        index += count * found
    if loose:
        out.append(["".join(loose), 1])
    return out


def text_of(value: str) -> Json:
    """A text of a call: itself, or its runs when it is long."""
    text = RECORDER.tokenize(value)
    return {"runs": runs_of(text)} if len(text) > LONG else text


def tokenized(value: Json) -> Json:
    """A JSON value of an argument, with a token for every folder that it names."""
    if isinstance(value, str):
        return RECORDER.tokenize(value)
    if isinstance(value, (list, tuple)):
        return [tokenized(item) for item in value]
    if isinstance(value, dict):
        return {key: tokenized(item) for key, item in value.items()}
    return value


def image_of(image: Any) -> Json:
    return (
        None
        if image is None
        else [image.mime_type, base64.b64encode(image.data).decode()]
    )


def path_text(value: Any) -> Json:
    return None if value is None else RECORDER.tokenize(str(value))


def sha(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def prepared_of(result: Any) -> Json:
    prompt = RECORDER.tokenize(result.prompt)
    return {
        "prompt": prompt
        if len(prompt) <= LONG
        else {"chars": len(prompt), "sha256": sha(prompt.encode("utf-8"))},
        "images": [[i.mime_type, len(i.data), sha(i.data)] for i in result.images],
        "skipped": [[RECORDER.tokenize(s.ref), s.reason.name] for s in result.skipped],
    }


def args_sniff(args: tuple[Any, ...], kwargs: dict[str, Any]) -> Json:
    return [base64.b64encode(args[0]).decode("ascii")]


def args_plain(args: tuple[Any, ...], kwargs: dict[str, Any]) -> Json:
    return tokenized(list(args))


def args_resolve(args: tuple[Any, ...], kwargs: dict[str, Any]) -> Json:
    setting = args[0]
    roots = args[1] if len(args) > 1 else kwargs.get("client_roots", ())
    return {
        "setting": tokenized(setting),
        "roots": [path_text(root) for root in roots],
        "cwd": path_text(kwargs.get("cwd")),
        "home": path_text(kwargs.get("home")),
    }


def args_prepare(args: tuple[Any, ...], kwargs: dict[str, Any]) -> Json:
    prompt, task_id, roots = args
    return {
        "prompt": text_of(prompt),
        "task": task_id,
        "roots": [path_text(root) for root in roots],
    }


def args_paths(args: tuple[Any, ...], kwargs: dict[str, Any]) -> Json:
    return [path_text(arg) if isinstance(arg, Path) else arg for arg in args]


def args_encode(args: tuple[Any, ...], kwargs: dict[str, Any]) -> Json:
    return [image_of(image) for image in args[0]]


def args_uri(args: tuple[Any, ...], kwargs: dict[str, Any]) -> Json:
    return [tokenized(args[0])]


def args_text(args: tuple[Any, ...], kwargs: dict[str, Any]) -> Json:
    return [text_of(args[0])]


def result_plain(result: Any) -> Json:
    return result


def result_paths(result: Any) -> Json:
    return [path_text(path) for path in result]


def result_parse(result: Any) -> Json:
    return [image_of(image) for image in result]


def result_ranges(result: Any) -> Json:
    return [list(pair) for pair in result]


def result_read(result: Any) -> Json:
    return [result.mime_type, len(result.data), sha(result.data)]


# name -> (arguments, answer, takes a tree)
FORMS: dict[str, tuple[Callable[..., Json], Callable[[Any], Json], bool]] = {
    "sniff_image_mime": (args_sniff, result_plain, False),
    "image_url": (args_plain, result_plain, False),
    "normalize_image_dirs": (args_plain, result_plain, False),
    "resolve_allowed_dirs": (args_resolve, result_paths, True),
    "file_uri_to_path": (args_uri, lambda r: path_text(r), False),
    "prepare_prompt_images": (args_prepare, prepared_of, True),
    "encode_prompt_images": (args_encode, result_plain, False),
    "parse_prompt_images": (args_plain, result_parse, False),
    "has_image_candidates": (args_text, result_plain, False),
    "_is_inside": (args_paths, result_plain, False),
    "_read_image": (args_paths, result_read, True),
    "_code_ranges": (args_text, result_ranges, False),
}


def record_call(
    name: str, args: tuple[Any, ...], kwargs: dict[str, Any], original: Any
) -> Any:
    """Run `original`, and record the call when a test made it."""
    local = RECORDER.local
    case = RECORDER.current
    if getattr(local, "depth", 0) or case is None:
        return original(*args, **kwargs)
    local.depth = 1
    try:
        make_args, make_result, takes_tree = FORMS[name]
        entry: dict[str, Any] = {"fn": name, "args": make_args(args, kwargs)}
        if takes_tree and RECORDER.root is not None:
            with RECORDER.lock:
                tree = snapshot(RECORDER.root)
                trees = case["trees"]
                if tree not in trees:
                    trees.append(tree)
                entry["tree"] = trees.index(tree)
        try:
            answer = original(*args, **kwargs)
        except li._Skip as skip:
            entry["skip"] = skip.reason.name
            raise
        except Exception as error:
            entry["error"] = type(error).__name__
            raise
        finally:
            with RECORDER.lock:
                case["calls"].append(entry)
        entry["out"] = make_result(answer)
        return answer
    finally:
        local.depth = 0


def wrap(name: str) -> None:
    original = getattr(li, name)

    @functools.wraps(original)
    def wrapper(*args: Any, **kwargs: Any) -> Any:
        return record_call(name, args, kwargs, original)

    setattr(li, name, wrapper)


def pytest_configure(config: pytest.Config) -> None:
    base = Path(os.path.realpath(tempfile.mkdtemp(prefix="li-env-", dir="/tmp")))
    RECORDER.places = {
        "temp": base / "T",
        "cwd": base / "cwd",
        "home": base / "home",
        "slashtmp": Path(os.path.realpath("/tmp")),
    }
    for name in ("temp", "cwd", "home"):
        RECORDER.places[name].mkdir()
    os.environ["TMPDIR"] = str(RECORDER.places["temp"])
    os.environ["HOME"] = str(RECORDER.places["home"])
    tempfile.tempdir = None
    os.chdir(RECORDER.places["cwd"])
    for name in TRACED:
        wrap(name)
    config.add_cleanup(lambda: shutil.rmtree(base, ignore_errors=True))


@pytest.fixture
def tmp_path() -> Iterator[Path]:
    """A short real folder in `/tmp`, in place of the long one that pytest makes."""
    base = Path(os.path.realpath(tempfile.mkdtemp(prefix="li-", dir="/tmp")))
    root = base / ("r" * PAD) if PAD else base
    root.mkdir(exist_ok=True)
    try:
        yield root
    finally:
        for path in base.rglob("*"):
            if not path.is_symlink():
                with contextlib.suppress(OSError):
                    path.chmod(0o755 if path.is_dir() else 0o644)
        shutil.rmtree(base, ignore_errors=True)


def signature_of(item: pytest.Item) -> set[str]:
    """The fixtures that the test asks for by name. An autouse fixture does not count."""
    function = getattr(item, "obj", None)
    return set(inspect.signature(function).parameters) if function else set()


def case_of(item: pytest.Item) -> dict[str, Any]:
    """The record of a test, made when it first comes up."""
    if item.nodeid not in RECORDER.cases:
        RECORDER.cases[item.nodeid] = {
            "id": item.nodeid.split("::", 1)[1],
            "seam": "monkeypatch" in signature_of(item),
            "outcome": "not run",
            "calls": [],
            "trees": [],
        }
    return RECORDER.cases[item.nodeid]


def pytest_runtest_setup(item: pytest.Item) -> None:
    case_of(item)


@pytest.hookimpl(wrapper=True)
def pytest_runtest_call(item: pytest.Item) -> Iterator[None]:
    root = getattr(item, "funcargs", {}).get("tmp_path")
    RECORDER.current = case_of(item)
    RECORDER.root = root if isinstance(root, Path) else None
    try:
        return (yield)
    finally:
        RECORDER.current = None
        RECORDER.root = None


def pytest_runtest_logreport(report: pytest.TestReport) -> None:
    case = RECORDER.cases.get(report.nodeid)
    if case is None:
        return
    if report.when == "call" or (report.when == "setup" and report.outcome != "passed"):
        case["outcome"] = report.outcome


def pytest_sessionfinish(session: pytest.Session) -> None:
    OUT.write_text(
        json.dumps(list(RECORDER.cases.values()), ensure_ascii=False), encoding="utf-8"
    )
