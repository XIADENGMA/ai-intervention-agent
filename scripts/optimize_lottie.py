#!/usr/bin/env python3
"""Lottie 动画的无损体积优化器：确定性、幂等，可用 ``--check`` 校验。

空态页随机出现的五个动画（``confetti``、``fireworks``、``shapes``、``windows``、
``checkmark``）和离线页的 ``overview`` 是设计库导出的「逐帧翻页」文件：两个顶层预合成，
预合成里每帧一个只活一帧的形状图层，没有关键帧、表达式、遮罩、特效或时间重映射。这样的
文件，体积几乎全在数字和编辑器元数据上，所以只做三步，每一步都不改变渲染结果：

1. 去编辑器元数据：删掉 ``nm``、``mn``、``ix``、``np``、``cix``。只有 After Effects 和
   表达式会读它们。文件里有表达式（某个属性带字符串 ``x``）时拒绝处理。``ln`` 和
   ``cl`` 保留：SVG 渲染器把它们写成图层元素的 ``id`` 与 ``class``。
2. 合并相邻的相同帧：同一预合成里首尾相接、内容完全一样（``ln``、``cl`` 也一样）的帧图层
   并成一个更长的图层。只处理图层互不重叠、没有 ``parent`` 和遮罩的预合成，否则叠放次序会
   变，其余原样留下。
3. 抹掉浮点噪声：``152.70000000000005`` 写成 ``152.7``，``277.0`` 写成 ``277``，误差
   不超过 5e-10（为什么不是 1e-9，见 ``_NOISE_EPSILON``）。绝对值不小于 1e15 的数原样保留。

不做有损处理：砍小数位会让边缘出现可见差异（实测两位小数就有）。输出是紧凑 JSON（无空格）
加一个换行，与 ``end-of-file-fixer`` 一致。

用法::

    uv run --frozen python scripts/optimize_lottie.py SOURCE.json DEST.json [DEST.json ...]
    uv run --frozen python scripts/optimize_lottie.py --check [FILE ...]

第一种把同一份优化结果写到每个目标（Web UI 与 VS Code 扩展各放一份，字节相同）。
第二种确认文件已是优化器的不动点；不带文件名时，检查随仓库发布的那五个（两处都查）和只在
Web UI 里的 ``overview.json``（离线页用，VS Code 扩展没有它）。
写完之后，对 Web UI 那份跑 ``scripts/precompress_static.py`` 生成 ``.gz`` / ``.br``。

``sprout.json`` 不在其中：它保持设计工具导出的原样，不经本脚本处理。
"""

from __future__ import annotations

import argparse
import json
import sys
from collections.abc import Sequence
from pathlib import Path
from typing import Any

REPO_ROOT = Path(__file__).resolve().parent.parent
WEB_LOTTIE_DIR = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "lottie"
VSCODE_LOTTIE_DIR = REPO_ROOT / "packages" / "vscode" / "lottie"

OPTIMIZED_NAMES = (
    "confetti.json",
    "fireworks.json",
    "shapes.json",
    "windows.json",
    "checkmark.json",
)
WEB_ONLY_NAMES = ("overview.json",)

EDITOR_KEYS = frozenset({"nm", "mn", "ix", "np", "cix"})

_FRAME_IDENTITY_KEYS = frozenset({"ind", "ip", "op", "nm", "mn"})
"""判断两个帧图层「内容相同」时不比较的键：它们只标识图层，不影响画面。

``ln`` 与 ``cl`` 不在其中：SVG 渲染器把它们写成元素的 ``id`` 与 ``class``，两帧的值不同就不能合并。
"""

_NOISE_EPSILON = 5e-10
_NOISE_MAX_DECIMALS = 9
"""取整到最多 9 位小数，误差不超过 ``_NOISE_EPSILON``。

``_NOISE_EPSILON`` 必须小于最细一级网格的间距（``10 ** -9``）。取整后的数离更粗一级网格的点至少
一个网格间距，只要这个间距大于误差，再跑一遍就不会再动它，输出才是自己的不动点（幂等，``--check``
也才能通过）。误差若取 ``1e-9``，位数用满 9 位的数离更粗的网格点刚好 ``1e-9``，会被再取整一次。
"""
_NOISE_MAX_MAGNITUDE = 1e15


class UnsafeLottie(ValueError):
    pass


def dumps(node: Any) -> str:
    return json.dumps(node, separators=(",", ":"), ensure_ascii=False, allow_nan=False)


def find_expression(node: Any, path: str = "$") -> str | None:
    if isinstance(node, dict):
        for key, value in node.items():
            here = f"{path}.{key}"
            if key == "x" and isinstance(value, str):
                return here
            found = find_expression(value, here)
            if found is not None:
                return found
    elif isinstance(node, list):
        for index, value in enumerate(node):
            found = find_expression(value, f"{path}[{index}]")
            if found is not None:
                return found
    return None


def strip_editor_meta(node: Any) -> Any:
    if isinstance(node, dict):
        return {
            key: strip_editor_meta(value)
            for key, value in node.items()
            if key not in EDITOR_KEYS
        }
    if isinstance(node, list):
        return [strip_editor_meta(value) for value in node]
    return node


def _layer_content(layer: dict[str, Any]) -> str:
    return dumps({k: v for k, v in layer.items() if k not in _FRAME_IDENTITY_KEYS})


def _is_flip_book(layers: list[Any]) -> bool:
    if not layers:
        return False
    for layer in layers:
        if not isinstance(layer, dict):
            return False
        if any(key in layer for key in ("parent", "tt", "td", "tp")):
            return False
        start, end = layer.get("ip"), layer.get("op")
        if not isinstance(start, int | float) or not isinstance(end, int | float):
            return False
        if not start < end:
            return False
    spans = sorted((layer["ip"], layer["op"]) for layer in layers)
    return all(spans[i][1] <= spans[i + 1][0] for i in range(len(spans) - 1))


def _merge_asset(asset: Any) -> Any:
    layers = asset.get("layers") if isinstance(asset, dict) else None
    if not isinstance(layers, list) or not _is_flip_book(layers):
        return asset
    frames: list[dict[str, Any]] = [item for item in layers if isinstance(item, dict)]
    runs: list[list[dict[str, Any]]] = []
    for layer in sorted(frames, key=lambda item: item["ip"]):
        if (
            runs
            and runs[-1][-1]["op"] == layer["ip"]
            and _layer_content(runs[-1][-1]) == _layer_content(layer)
        ):
            runs[-1].append(layer)
        else:
            runs.append([layer])
    merged = {id(run[0]): {**run[0], "op": run[-1]["op"]} for run in runs}
    return {
        **asset,
        "layers": [merged[id(item)] for item in frames if id(item) in merged],
    }


def merge_hold_frames(doc: dict[str, Any]) -> dict[str, Any]:
    assets = doc.get("assets")
    if not isinstance(assets, list):
        return dict(doc)
    return {**doc, "assets": [_merge_asset(asset) for asset in assets]}


def _snap(value: float) -> float | int:
    if value != value or abs(value) >= _NOISE_MAX_MAGNITUDE:
        return value
    for decimals in range(_NOISE_MAX_DECIMALS + 1):
        rounded = round(value, decimals)
        if abs(rounded - value) <= _NOISE_EPSILON:
            return int(rounded) if rounded == int(rounded) else rounded
    return value


def snap_float_noise(node: Any) -> Any:
    if isinstance(node, bool) or node is None or isinstance(node, str):
        return node
    if isinstance(node, float):
        snapped = _snap(node)
        return 0 if snapped == 0 else snapped
    if isinstance(node, int):
        return node
    if isinstance(node, dict):
        return {key: snap_float_noise(value) for key, value in node.items()}
    if isinstance(node, list):
        return [snap_float_noise(value) for value in node]
    return node


def optimize(doc: dict[str, Any]) -> dict[str, Any]:
    where = find_expression(doc)
    if where is not None:
        raise UnsafeLottie(f"expression at {where}")
    return snap_float_noise(merge_hold_frames(strip_editor_meta(doc)))


def optimized_text(raw: str) -> str:
    doc = json.loads(raw)
    if not isinstance(doc, dict):
        raise UnsafeLottie("a Lottie file is a JSON object")
    return dumps(optimize(doc)) + "\n"


def _read(path: Path) -> str:
    return path.read_text(encoding="utf-8")


def _default_check_targets() -> list[Path]:
    both = [
        directory / name
        for directory in (WEB_LOTTIE_DIR, VSCODE_LOTTIE_DIR)
        for name in OPTIMIZED_NAMES
    ]
    return both + [WEB_LOTTIE_DIR / name for name in WEB_ONLY_NAMES]


def _write(source: Path, destinations: Sequence[Path]) -> int:
    try:
        text = optimized_text(_read(source))
    except (OSError, ValueError) as error:
        print(f"{source}: {error}", file=sys.stderr)
        return 1
    before = source.stat().st_size
    payload = text.encode("utf-8")
    for destination in destinations:
        destination.parent.mkdir(parents=True, exist_ok=True)
        destination.write_bytes(payload)
        saved = 100.0 * (1 - len(payload) / before) if before else 0.0
        print(f"{destination}: {before} -> {len(payload)} bytes ({saved:.1f}% smaller)")
    return 0


def _check(files: Sequence[Path]) -> int:
    failures = 0
    for path in files:
        try:
            current = _read(path)
            expected = optimized_text(current)
        except (OSError, ValueError) as error:
            print(f"{path}: {error}", file=sys.stderr)
            failures += 1
            continue
        if current != expected:
            print(
                f"{path}: not what scripts/optimize_lottie.py writes "
                f"({len(current)} bytes, it would write {len(expected)})",
                file=sys.stderr,
            )
            failures += 1
    return 1 if failures else 0


def main(argv: Sequence[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    parser.add_argument(
        "--check",
        action="store_true",
        help="check that the files are what this script writes (exit 1 if not)",
    )
    parser.add_argument(
        "paths",
        nargs="*",
        type=Path,
        help="SOURCE DEST [DEST ...] to write; with --check, the files to check",
    )
    args = parser.parse_args(argv)

    if args.check:
        return _check(args.paths or _default_check_targets())
    if len(args.paths) < 2:
        parser.error("give SOURCE and at least one DEST (or use --check)")
    return _write(args.paths[0], args.paths[1:])


if __name__ == "__main__":
    sys.exit(main())
