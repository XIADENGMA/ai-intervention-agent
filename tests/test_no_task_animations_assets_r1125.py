"""The six no-task animations as files: where they are and what the page may assume about them.

The page draws one at random each time it opens. The draw cannot know a file from another, so these
tests hold every file to what the page does with it: the player must be able to run it, dark mode
must be able to invert its colours, and the Web UI and the extension must ship the same bytes and
name the same six. The Rust rewrite lists those six in ``aiia-ui-lottie`` and ``webview.ts``.
"""

from __future__ import annotations

import gzip
import importlib.util
import json
import re
import sys
from collections.abc import Iterator
from pathlib import Path
from types import ModuleType
from typing import Any

import pytest

REPO_ROOT = Path(__file__).resolve().parent.parent
WEB_DIR = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "lottie"
VSCODE_DIR = REPO_ROOT / "packages" / "vscode" / "lottie"
PLAYER_RS = REPO_ROOT / "crates" / "aiia-ui-lottie" / "src" / "player.rs"
SERVICE_WORKER = (
    REPO_ROOT
    / "src"
    / "ai_intervention_agent"
    / "static"
    / "js"
    / "notification-service-worker.js"
)
WEBVIEW_TS = REPO_ROOT / "packages" / "vscode" / "webview.ts"


def _load_script() -> ModuleType:
    spec = importlib.util.spec_from_file_location(
        "r1125_assets_optimize_lottie", REPO_ROOT / "scripts" / "optimize_lottie.py"
    )
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    return module


optimizer = _load_script()
FILES: tuple[str, ...] = ("sprout.json", *optimizer.OPTIMIZED_NAMES)


def _load(path: Path) -> dict[str, Any]:
    data = json.loads(path.read_text(encoding="utf-8"))
    assert isinstance(data, dict)
    return data


def _walk(node: Any) -> Iterator[dict[str, Any]]:
    """Every object in a document."""
    if isinstance(node, dict):
        yield node
        for value in node.values():
            yield from _walk(value)
    elif isinstance(node, list):
        for value in node:
            yield from _walk(value)


def _all_layers(doc: dict[str, Any]) -> list[dict[str, Any]]:
    layers = list(doc.get("layers", []))
    for asset in doc.get("assets", []):
        layers.extend(asset.get("layers", []))
    return layers


def _is_color(values: Any) -> bool:
    return (
        isinstance(values, list)
        and len(values) in (3, 4)
        and all(
            isinstance(v, int | float) and not isinstance(v, bool) and 0 <= v <= 1
            for v in values
        )
    )


def _lottie_names(source: str, marker: str) -> list[str]:
    """The ``*.json`` file names in the array that starts at ``marker`` (up to its closing bracket).

    ``marker`` must end at the opening ``[`` of the array so an earlier ``]`` in a type like
    ``&[&str]`` is not mistaken for the end of the list.
    """
    start = source.index(marker) + len(marker)
    end = source.index("]", start)
    return re.findall(r"([A-Za-z0-9_.-]+\.json)", source[start:end])


@pytest.mark.parametrize("name", FILES)
class TestEachFile:
    def test_the_web_ui_and_the_extension_ship_the_same_bytes(self, name: str) -> None:
        assert (WEB_DIR / name).read_bytes() == (VSCODE_DIR / name).read_bytes()

    def test_it_is_a_lottie_the_player_can_run(self, name: str) -> None:
        doc = _load(WEB_DIR / name)
        assert isinstance(doc["v"], str)
        assert 0 < doc["fr"] <= 60
        assert 0 <= doc["ip"] < doc["op"]
        assert doc["w"] == doc["h"] > 0, "the page shows it in a square"
        seconds = (doc["op"] - doc["ip"]) / doc["fr"]
        assert 0.5 <= seconds <= 10, "a loop that is neither a blink nor a film"
        assert doc["layers"], "nothing to draw"
        assert all(isinstance(layer, dict) and "ty" in layer for layer in doc["layers"])

    def test_it_is_only_shapes_so_it_needs_no_file_font_or_script(
        self, name: str
    ) -> None:
        doc = _load(WEB_DIR / name)
        assert {layer["ty"] for layer in _all_layers(doc)} <= {0, 3, 4}, (
            "precompositions, nulls and shapes: no image, text, solid, audio or camera layers"
        )
        assert "fonts" not in doc and "chars" not in doc
        for asset in doc.get("assets", []):
            assert not {"p", "u", "e"} & asset.keys(), "an asset that is an image file"
        assert not any(obj.get("ddd") == 1 for obj in _walk(doc)), "no 3D layers"
        assert not any("ef" in obj for obj in _walk(doc)), "no effects"
        assert optimizer.find_expression(doc) is None, "no expressions"

    def test_dark_mode_can_invert_every_colour(self, name: str) -> None:
        doc = _load(WEB_DIR / name)
        assert not any(obj.get("ty") in ("gf", "gs") for obj in _walk(doc)), (
            "a gradient stays light in dark mode"
        )
        painted = [obj for obj in _walk(doc) if obj.get("ty") in ("fl", "st")]
        assert painted, "a file with no fill or stroke draws nothing"
        for obj in painted:
            colour = obj.get("c")
            assert isinstance(colour, dict), obj
            stops = colour.get("k")
            if _is_color(stops):
                continue
            assert isinstance(stops, list) and stops, obj
            for keyframe in stops:
                assert _is_color(keyframe.get("s")), keyframe
                assert "e" not in keyframe or _is_color(keyframe["e"]), keyframe

    def test_the_compressed_copies_say_the_same(self, name: str) -> None:
        brotli = pytest.importorskip("brotli")
        raw = (WEB_DIR / name).read_bytes()
        assert gzip.decompress((WEB_DIR / f"{name}.gz").read_bytes()) == raw
        assert brotli.decompress((WEB_DIR / f"{name}.br").read_bytes()) == raw


class TestTheListsThatNameThem:
    def test_the_rust_player_names_the_six_and_the_first_is_the_fallback(self) -> None:
        source = PLAYER_RS.read_text(encoding="utf-8")
        assert "pub const ANIMATION_URL: &str = ANIMATION_URLS[0];" in source
        listed = _lottie_names(source, "pub const ANIMATION_URLS: &[&str] = &[")
        assert listed == list(FILES)

    def test_the_extension_names_the_same_six(self) -> None:
        source = WEBVIEW_TS.read_text(encoding="utf-8")
        assert _lottie_names(source, "const NO_CONTENT_LOTTIE_FILES = [") == list(FILES)

    def test_the_service_worker_keeps_them_for_offline_use(self) -> None:
        worker = SERVICE_WORKER.read_text(encoding="utf-8")
        assert r"/^\/static\/lottie\//" in worker

    def test_the_extension_ships_those_six_and_no_other_animation(self) -> None:
        assert sorted(path.name for path in VSCODE_DIR.glob("*")) == sorted(FILES)

    def test_the_web_ui_has_the_six_among_its_files(self) -> None:
        assert set(FILES) <= {path.name for path in WEB_DIR.glob("*.json")}

    def test_the_five_optimized_files_are_the_optimizer_fixed_point(self) -> None:
        assert optimizer.main(["--check"]) == 0
