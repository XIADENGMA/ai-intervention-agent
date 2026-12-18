"""``scripts/optimize_lottie.py``: the three lossless steps, the refusals and the command line.

The steps are tested on small synthetic files, each case being one way the step could change what a file draws
(or its bytes for no reason). That the five shipped files come out of the script unchanged is checked in
``test_no_task_animations_assets_r1125.py``.
"""

from __future__ import annotations

import copy
import importlib.util
import json
import random
import subprocess
import sys
from pathlib import Path
from types import ModuleType
from typing import Any

import pytest

REPO_ROOT = Path(__file__).resolve().parent.parent
SCRIPT = REPO_ROOT / "scripts" / "optimize_lottie.py"


def _load_script() -> ModuleType:
    spec = importlib.util.spec_from_file_location("r1125_optimize_lottie", SCRIPT)
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    return module


opt = _load_script()

BOUND = 5e-10


def frame(ip: int, op: int, content: str = "a", **extra: Any) -> dict[str, Any]:
    """One frame layer of a flip book: it lives from ``ip`` to ``op`` and draws ``content``."""
    return {
        "ty": 4,
        "ind": ip + 1,
        "nm": f"frame {ip}",
        "ip": ip,
        "op": op,
        "st": 0,
        "shapes": [{"ty": "sh", "d": content}],
        **extra,
    }


def asset(*layers: dict[str, Any], asset_id: str = "comp_0") -> dict[str, Any]:
    return {"id": asset_id, "layers": list(layers)}


def document(*assets: dict[str, Any], **extra: Any) -> dict[str, Any]:
    return {
        "v": "5.7.0",
        "fr": 30,
        "ip": 0,
        "op": 10,
        "w": 100,
        "h": 100,
        "layers": [
            {"ty": 0, "refId": "comp_0", "ip": 0, "op": 5},
            {"ty": 0, "refId": "comp_0", "ip": 5, "op": 10},
        ],
        "assets": list(assets),
        **extra,
    }


def merged_layers(doc: dict[str, Any], index: int = 0) -> list[dict[str, Any]]:
    return opt.merge_hold_frames(doc)["assets"][index]["layers"]


class TestStripEditorMeta:
    def test_editor_keys_go_at_every_depth_and_everything_else_stays(self) -> None:
        doc = {
            "nm": "Comp",
            "ln": "layer-id",
            "cl": "layer-class",
            "ty": 4,
            "ind": 3,
            "ks": {
                "o": {"a": 0, "k": 100, "ix": 11},
                "p": {"s": True, "x": {"a": 0, "k": 1}},
            },
            "shapes": [
                {
                    "ty": "gr",
                    "nm": "Group",
                    "np": 3,
                    "cix": 2,
                    "it": [{"ty": "fl", "mn": "ADBE", "ix": 1}],
                }
            ],
            "flag": False,
            "none": None,
        }
        assert opt.strip_editor_meta(doc) == {
            "ln": "layer-id",
            "cl": "layer-class",
            "ty": 4,
            "ind": 3,
            "ks": {"o": {"a": 0, "k": 100}, "p": {"s": True, "x": {"a": 0, "k": 1}}},
            "shapes": [{"ty": "gr", "it": [{"ty": "fl"}]}],
            "flag": False,
            "none": None,
        }

    def test_the_input_is_not_changed(self) -> None:
        doc = {"nm": "a", "layers": [{"nm": "b", "ix": 1, "k": [{"nm": "c"}]}]}
        before = copy.deepcopy(doc)
        opt.strip_editor_meta(doc)
        assert doc == before

    def test_values_that_are_not_containers_come_back_as_they_are(self) -> None:
        assert opt.strip_editor_meta(7) == 7
        assert opt.strip_editor_meta("nm") == "nm"
        assert opt.strip_editor_meta(None) is None


class TestMergeHoldFrames:
    def test_identical_back_to_back_frames_become_one_longer_frame(self) -> None:
        layers = merged_layers(
            document(asset(frame(0, 1), frame(1, 2), frame(2, 3, "b"), frame(3, 4)))
        )
        assert [
            (layer["ip"], layer["op"], layer["shapes"][0]["d"]) for layer in layers
        ] == [
            (0, 2, "a"),
            (2, 3, "b"),
            (3, 4, "a"),
        ], "the last 'a' does not touch the first, so it is not part of it"
        assert layers[0]["ind"] == 1, "the first frame of a run is the one that stays"

    def test_a_long_run_is_one_frame(self) -> None:
        layers = merged_layers(document(asset(*(frame(n, n + 1) for n in range(100)))))
        assert [(layer["ip"], layer["op"]) for layer in layers] == [(0, 100)]

    def test_frames_with_a_gap_between_them_are_not_merged(self) -> None:
        layers = merged_layers(document(asset(frame(0, 1), frame(2, 3))))
        assert [(layer["ip"], layer["op"]) for layer in layers] == [(0, 1), (2, 3)]

    def test_frames_that_overlap_leave_the_asset_alone(self) -> None:
        doc = document(asset(frame(0, 2), frame(1, 3)))
        assert opt.merge_hold_frames(doc) == doc

    @pytest.mark.parametrize("key", ["parent", "tt", "td", "tp"])
    def test_a_layer_that_stacks_with_another_leaves_the_asset_alone(
        self, key: str
    ) -> None:
        doc = document(asset(frame(0, 1), {**frame(1, 2), key: 1}))
        assert opt.merge_hold_frames(doc) == doc

    @pytest.mark.parametrize(
        "layers",
        [
            [frame(0, 0), frame(0, 1)],
            [frame(1, 0), frame(2, 3)],
            [{"ty": 4, "ip": 0, "shapes": []}, frame(1, 2)],
            [{"ty": 4, "ip": "0", "op": 1}, frame(1, 2)],
            [frame(0, 1), None],
            [frame(0, 1), "layer"],
            [],
        ],
    )
    def test_frames_that_are_not_a_flip_book_leave_the_asset_alone(
        self, layers: list[Any]
    ) -> None:
        doc = document({"id": "comp_0", "layers": layers})
        assert opt.merge_hold_frames(doc) == doc

    @pytest.mark.parametrize(
        "change",
        [
            {"st": 1},
            {"sr": 2},
            {"tm": {"a": 0, "k": 3}},
            {"shapes": [{"ty": "sh", "d": "other"}]},
            {"ln": "second"},
            {"cl": "second"},
            {"ao": 1},
            {"ty": 3},
        ],
    )
    def test_frames_that_differ_in_anything_that_shows_are_not_merged(
        self, change: dict[str, Any]
    ) -> None:
        layers = merged_layers(document(asset(frame(0, 1), frame(1, 2, **change))))
        assert [(layer["ip"], layer["op"]) for layer in layers] == [(0, 1), (1, 2)]

    def test_frames_that_differ_only_in_what_names_them_are_merged(self) -> None:
        layers = merged_layers(
            document(
                asset(frame(0, 1, nm="one", mn="x"), frame(1, 2, nm="two", mn="y"))
            )
        )
        assert [(layer["ip"], layer["op"]) for layer in layers] == [(0, 2)]

    def test_the_order_of_the_layers_is_kept(self) -> None:
        layers = merged_layers(
            document(asset(frame(2, 3, "b"), frame(1, 2), frame(0, 1)))
        )
        assert [
            (layer["ip"], layer["op"], layer["shapes"][0]["d"]) for layer in layers
        ] == [
            (2, 3, "b"),
            (0, 2, "a"),
        ]

    def test_only_the_assets_are_merged_and_each_on_its_own_terms(self) -> None:
        flip_book = asset(frame(0, 1), frame(1, 2), asset_id="comp_0")
        overlapping = asset(frame(0, 2), frame(1, 3), asset_id="comp_1")
        doc = document(flip_book, overlapping)
        merged = opt.merge_hold_frames(doc)
        assert [
            (layer["ip"], layer["op"]) for layer in merged["assets"][0]["layers"]
        ] == [(0, 2)]
        assert merged["assets"][1] == overlapping
        assert merged["layers"] == doc["layers"], (
            "the two top-level layers play one after another"
        )

    def test_a_document_without_usable_assets_comes_back_equal(self) -> None:
        for doc in (
            {"layers": []},
            {"assets": None},
            {"assets": "x"},
            {"assets": [None, 3, {"id": "a"}, {"id": "b", "layers": "x"}]},
        ):
            assert opt.merge_hold_frames(doc) == doc

    def test_the_input_is_not_changed(self) -> None:
        doc = document(asset(frame(0, 1), frame(1, 2), frame(2, 3, "b")))
        before = copy.deepcopy(doc)
        opt.merge_hold_frames(doc)
        assert doc == before


class TestSnapFloatNoise:
    @pytest.mark.parametrize(
        ("value", "expected"),
        [
            (152.70000000000005, 152.7),
            (0.30000000000000004, 0.3),
            (277.0, 277),
            (-3.0, -3),
            (-0.0, 0),
            (1e-12, 0),
            (-1e-12, 0),
            (0.123456, 0.123456),
            (1e-06, 1e-06),
            (12345.678, 12345.678),
            (-0.5, -0.5),
        ],
    )
    def test_noise_goes_and_numbers_that_mean_something_stay(
        self, value: float, expected: float
    ) -> None:
        got = opt.snap_float_noise(value)
        assert got == expected
        assert type(got) is type(expected)

    @pytest.mark.parametrize("value", [1e15, -1e15, 1e22, -1e22, 1.5e300])
    def test_a_float_too_large_to_have_noise_is_left_as_written(
        self, value: float
    ) -> None:
        got = opt.snap_float_noise(value)
        assert got == value and isinstance(got, float)
        assert opt.dumps([got]) == json.dumps([value])

    def test_what_is_not_a_float_is_left_alone(self) -> None:
        assert opt.snap_float_noise(True) is True
        assert opt.snap_float_noise(False) is False
        assert opt.snap_float_noise(None) is None
        assert opt.snap_float_noise("1.0") == "1.0"
        assert opt.snap_float_noise(12) == 12
        assert opt.snap_float_noise(10**30) == 10**30

    def test_not_a_number_and_infinity_come_back_for_the_writer_to_refuse(self) -> None:
        assert opt.snap_float_noise(float("inf")) == float("inf")
        assert opt.snap_float_noise(float("-inf")) == float("-inf")
        assert opt.snap_float_noise(float("nan")) != opt.snap_float_noise(float("nan"))

    def test_it_reaches_into_lists_and_objects(self) -> None:
        assert opt.snap_float_noise(
            {"k": [{"s": [1.0, 2.5, 152.70000000000005], "t": -0.0}], "a": None}
        ) == {"k": [{"s": [1, 2.5, 152.7], "t": 0}], "a": None}

    def test_the_bound_is_below_the_finest_grid_which_is_what_makes_a_second_pass_a_no_op(
        self,
    ) -> None:
        assert opt._NOISE_EPSILON == BOUND
        assert BOUND < 10.0**-opt._NOISE_MAX_DECIMALS

    def test_a_number_that_the_bound_would_round_twice_is_rounded_once(self) -> None:
        once = opt.snap_float_noise(-0.0006203889)
        assert once == -0.000620389
        assert opt.snap_float_noise(once) == once

    def test_no_number_moves_by_more_than_the_bound_and_a_second_pass_changes_nothing(
        self,
    ) -> None:
        rng = random.Random(1125)
        samples: list[float] = []
        for magnitude in (1e-3, 1.0, 1e3, 1e6, 1e9):
            samples.extend(rng.uniform(-magnitude, magnitude) for _ in range(2000))
        for decimals in range(opt._NOISE_MAX_DECIMALS + 1):
            for magnitude in (1.0, 1e3, 1e6):
                for _ in range(500):
                    base = round(rng.uniform(-magnitude, magnitude), decimals)
                    samples.append(base + rng.uniform(-2e-9, 2e-9))
        for value in samples:
            snapped = opt.snap_float_noise(value)
            assert abs(snapped - value) <= BOUND, (value, snapped)
            assert opt.snap_float_noise(snapped) == snapped, (value, snapped)


class TestOptimize:
    def test_an_expression_is_refused_with_where_it_is(self) -> None:
        doc = document(asset(frame(0, 1)))
        doc["assets"][0]["layers"][0]["ks"] = {
            "o": {"a": 0, "k": 1, "x": "wiggle(2, 3)"}
        }
        with pytest.raises(
            opt.UnsafeLottie, match=r"\$\.assets\[0\]\.layers\[0\]\.ks\.o\.x"
        ):
            opt.optimize(doc)

    def test_a_split_position_is_not_an_expression(self) -> None:
        doc = document(
            asset(
                frame(
                    0,
                    1,
                    ks={"p": {"s": True, "x": {"a": 0, "k": 1}, "y": {"a": 0, "k": 2}}},
                )
            )
        )
        assert opt.find_expression(doc) is None
        assert opt.optimize(doc)["assets"][0]["layers"][0]["ks"]["p"]["x"] == {
            "a": 0,
            "k": 1,
        }

    def test_the_steps_together(self) -> None:
        doc = document(
            asset(
                frame(0, 1, ks={"o": {"a": 0, "k": 100.0, "ix": 11}}),
                frame(1, 2, ks={"o": {"a": 0, "k": 100.0, "ix": 11}}),
                frame(2, 3, "b", ks={"o": {"a": 0, "k": 99.99999999999997, "ix": 11}}),
            )
        )
        out = opt.optimize(doc)
        layers = out["assets"][0]["layers"]
        assert [(layer["ip"], layer["op"]) for layer in layers] == [(0, 2), (2, 3)]
        assert layers[0]["ks"] == {"o": {"a": 0, "k": 100}}
        assert layers[1]["ks"] == {"o": {"a": 0, "k": 100}}
        assert all("nm" not in layer for layer in layers)

    def test_it_is_idempotent_and_leaves_its_input_alone(self) -> None:
        doc = document(
            asset(
                *(
                    frame(n, n + 1, "a" if n % 3 else "b", ks={"r": 1.0 / 3.0})
                    for n in range(30)
                )
            )
        )
        before = copy.deepcopy(doc)
        once = opt.optimize(doc)
        assert doc == before
        assert opt.optimize(once) == once


class TestOptimizedText:
    def test_the_text_is_compact_with_one_newline_at_the_end(self) -> None:
        text = opt.optimized_text('{ "a" : [1, 2.0, {"b": null}], "c": "x y" }\n\n')
        assert text == '{"a":[1,2,{"b":null}],"c":"x y"}\n'

    def test_non_ascii_text_is_kept_as_it_is(self) -> None:
        assert opt.optimized_text('{"cm": "\\u5e27 \\u00e9"}') == '{"cm":"帧 é"}\n'

    def test_the_text_does_not_depend_on_how_the_file_was_written(self) -> None:
        a = opt.optimized_text('{"b":1,"a":[1.0,2]}')
        b = opt.optimized_text('{\n  "b": 1,\n  "a": [1.0, 2]\n}\n')
        assert a == b

    @pytest.mark.parametrize("raw", ["[]", "3", '"x"', "null", "true"])
    def test_a_file_that_is_not_an_object_is_refused(self, raw: str) -> None:
        with pytest.raises(opt.UnsafeLottie):
            opt.optimized_text(raw)

    @pytest.mark.parametrize(
        "raw", ['{"a": NaN}', '{"a": Infinity}', '{"a": [-Infinity]}']
    )
    def test_not_a_number_is_refused_because_it_is_not_json(self, raw: str) -> None:
        with pytest.raises(ValueError, match="not JSON compliant"):
            opt.optimized_text(raw)

    def test_text_that_is_not_json_is_refused(self) -> None:
        with pytest.raises(json.JSONDecodeError):
            opt.optimized_text("{not json")


class TestCommandLine:
    def _lottie(self, path: Path) -> Path:
        doc = document(asset(frame(0, 1), frame(1, 2), frame(2, 3, "b")))
        path.write_text(json.dumps(doc, indent=2), encoding="utf-8")
        return path

    def test_it_writes_the_same_bytes_to_every_destination_and_says_what_it_saved(
        self, tmp_path: Path, capsys: pytest.CaptureFixture[str]
    ) -> None:
        source = self._lottie(tmp_path / "in.json")
        web, vscode = (
            tmp_path / "web" / "x.json",
            tmp_path / "vscode" / "deep" / "x.json",
        )
        assert opt.main([str(source), str(web), str(vscode)]) == 0
        expected = opt.optimized_text(source.read_text(encoding="utf-8")).encode(
            "utf-8"
        )
        assert web.read_bytes() == expected == vscode.read_bytes()
        out = capsys.readouterr()
        assert out.err == ""
        assert str(web) in out.out and str(vscode) in out.out and "% smaller" in out.out

    def test_what_it_wrote_passes_its_own_check(self, tmp_path: Path) -> None:
        source = self._lottie(tmp_path / "in.json")
        dest = tmp_path / "out.json"
        assert opt.main([str(source), str(dest)]) == 0
        assert opt.main(["--check", str(dest)]) == 0

    def test_the_check_fails_for_a_file_it_would_write_differently(
        self, tmp_path: Path, capsys: pytest.CaptureFixture[str]
    ) -> None:
        source = self._lottie(tmp_path / "in.json")
        assert opt.main(["--check", str(source)]) == 1
        err = capsys.readouterr().err
        assert str(source) in err and "scripts/optimize_lottie.py" in err

    def test_the_check_names_every_file_that_fails_and_still_looks_at_the_rest(
        self, tmp_path: Path, capsys: pytest.CaptureFixture[str]
    ) -> None:
        good = tmp_path / "good.json"
        assert opt.main([str(self._lottie(tmp_path / "in.json")), str(good)]) == 0
        capsys.readouterr()
        missing, broken = tmp_path / "missing.json", tmp_path / "broken.json"
        broken.write_text("{nope", encoding="utf-8")
        assert opt.main(["--check", str(missing), str(good), str(broken)]) == 1
        err = capsys.readouterr().err
        assert str(missing) in err and str(broken) in err and str(good) not in err

    def test_a_file_that_cannot_be_written_for_is_reported_and_nothing_is_created(
        self, tmp_path: Path, capsys: pytest.CaptureFixture[str]
    ) -> None:
        dest = tmp_path / "out.json"
        broken = tmp_path / "broken.json"
        broken.write_text("{nope", encoding="utf-8")
        for source in (tmp_path / "missing.json", broken):
            assert opt.main([str(source), str(dest)]) == 1
            assert str(source) in capsys.readouterr().err
        expression = tmp_path / "expression.json"
        doc = document(asset(frame(0, 1, ks={"o": {"x": "time"}})))
        expression.write_text(json.dumps(doc), encoding="utf-8")
        assert opt.main([str(expression), str(dest)]) == 1
        assert "expression" in capsys.readouterr().err
        assert not dest.exists()

    def test_not_a_number_in_a_file_is_reported_and_nothing_is_created(
        self, tmp_path: Path, capsys: pytest.CaptureFixture[str]
    ) -> None:
        source = tmp_path / "nan.json"
        source.write_text('{"layers": [], "k": NaN}', encoding="utf-8")
        dest = tmp_path / "out.json"
        assert opt.main([str(source), str(dest)]) == 1
        assert "not JSON compliant" in capsys.readouterr().err
        assert not dest.exists()

    @pytest.mark.parametrize("argv", [[], ["only-one.json"]])
    def test_a_write_needs_a_source_and_a_destination(self, argv: list[str]) -> None:
        with pytest.raises(SystemExit) as raised:
            opt.main(argv)
        assert raised.value.code == 2

    def test_the_check_without_files_looks_at_the_files_the_repo_ships(self) -> None:
        targets = opt._default_check_targets()
        assert len(targets) == 2 * len(opt.OPTIMIZED_NAMES) + len(opt.WEB_ONLY_NAMES)
        assert {path.name for path in targets} == set(opt.OPTIMIZED_NAMES) | set(
            opt.WEB_ONLY_NAMES
        )
        assert {path.parent for path in targets} == {
            opt.WEB_LOTTIE_DIR,
            opt.VSCODE_LOTTIE_DIR,
        }
        # The files that only the Web UI ships (the animation of the offline page) are checked
        # in the Web UI folder and nowhere else.
        assert {path.parent for path in targets if path.name in opt.WEB_ONLY_NAMES} == {
            opt.WEB_LOTTIE_DIR
        }
        assert opt.main(["--check"]) == 0

    def test_it_runs_as_a_program(self, tmp_path: Path) -> None:
        completed = subprocess.run(
            [sys.executable, str(SCRIPT), "--check"],
            capture_output=True,
            check=False,
            cwd=tmp_path,
            text=True,
            timeout=60,
        )
        assert completed.returncode == 0, completed.stderr
        assert completed.stdout == "" and completed.stderr == ""
