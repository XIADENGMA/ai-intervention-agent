"""各 Web UI locale JSON 的 key 集合、叶子类型与 ``{{placeholder}}`` 须一致。

结构与类型 parity 保证 ``t()`` 回落路径一致；占位符 parity 防止插值丢参数。
另有 VS Code ``packages/vscode/locales`` 镜像检查。
"""

from __future__ import annotations

import json
import re
import unittest
from pathlib import Path
from typing import Any

REPO_ROOT = Path(__file__).resolve().parent.parent
LOCALES_DIR = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "locales"
VSCODE_LOCALES_DIR = REPO_ROOT / "packages" / "vscode" / "locales"


def _load_locales(dir_path: Path = LOCALES_DIR) -> dict[str, dict[str, Any]]:
    """Load every ``*.json`` under the given locale directory."""
    result: dict[str, dict[str, Any]] = {}
    for path in sorted(dir_path.glob("*.json")):
        result[path.stem] = json.loads(path.read_text(encoding="utf-8"))
    return result


def _flatten_paths(data: Any, prefix: str = "") -> dict[str, str]:
    """Flatten a nested locale dict into ``dotted.path → typeof(leaf)``.

    Leaf types are either ``"str"`` (value is a translated string) or
    ``"obj"`` (value is a nested namespace). Keys that are literal
    strings containing ``.`` (see ``page.skipToContent`` in en.json,
    which is historically flat for compatibility) are preserved as-is
    by joining with the full prefix. The dotted notation in the key
    itself is respected because both locales would encode it the same
    way.
    """
    out: dict[str, str] = {}
    if isinstance(data, dict):
        for k, v in data.items():
            # feat-zhtw-locale (§3.3): 顶层 ``_meta`` 是某些 locale（zh-TW）
            # 用来记录翻译元数据（derivedFrom / source / translationNote）的
            # 约定，i18n.js 的 ``t()`` 永远不会访问它（caller 不会写 t("_meta.x")）。
            # 这里在结构对比时跳过，避免把元数据当作"漂移"。
            if prefix == "" and k.startswith("_"):
                continue
            path = f"{prefix}.{k}" if prefix else k
            if isinstance(v, dict):
                out[path] = "obj"
                out.update(_flatten_paths(v, path))
            else:
                out[path] = "str"
    return out


PLACEHOLDER_RE = re.compile(r"\{\{\s*(\w+)\s*\}\}")


def _collect_placeholders(data: Any, prefix: str = "") -> dict[str, set[str]]:
    """Return ``dotted.path → {placeholder_names}`` for every leaf string.

    A placeholder is a ``{{name}}`` sequence (whitespace-tolerant). Any
    string leaf is included even if empty set (e.g. ``"page.cancel"``
    has no placeholders; it still appears in the output with value
    ``frozenset()``)."""
    out: dict[str, set[str]] = {}
    if isinstance(data, dict):
        for k, v in data.items():
            path = f"{prefix}.{k}" if prefix else k
            if isinstance(v, dict):
                out.update(_collect_placeholders(v, path))
            elif isinstance(v, str):
                out[path] = set(PLACEHOLDER_RE.findall(v))
    return out


class TestLocalesExist(unittest.TestCase):
    """Minimum invariant: at least ``en`` + ``zh-CN`` exist and load
    without exceptions. If either disappears, every subsequent test
    would silently pass on the remaining half, so this guard must come
    first."""

    def test_locales_directory_exists(self) -> None:
        self.assertTrue(
            LOCALES_DIR.is_dir(),
            msg=f"Expected {LOCALES_DIR} to be a directory containing *.json locales",
        )

    def test_en_locale_loadable(self) -> None:
        path = LOCALES_DIR / "en.json"
        self.assertTrue(path.is_file(), msg=f"Missing {path}")
        json.loads(path.read_text(encoding="utf-8"))

    def test_zh_cn_locale_loadable(self) -> None:
        path = LOCALES_DIR / "zh-CN.json"
        self.assertTrue(path.is_file(), msg=f"Missing {path}")
        json.loads(path.read_text(encoding="utf-8"))


class TestStructuralParity(unittest.TestCase):
    """Every locale MUST expose the same (key, type) pairs. ``en`` is
    the authoritative reference."""

    @classmethod
    def setUpClass(cls) -> None:
        cls.locales = _load_locales()
        assert "en" in cls.locales, "en.json is required as the reference locale"
        cls.reference_paths = _flatten_paths(cls.locales["en"])

    def test_all_locales_have_same_key_set(self) -> None:
        ref_keys = set(self.reference_paths)
        for name, data in self.locales.items():
            if name == "en":
                continue
            got = set(_flatten_paths(data))
            missing = sorted(ref_keys - got)
            extra = sorted(got - ref_keys)
            if missing or extra:
                self.fail(
                    f"Locale {name!r} drifted from en.json reference.\n"
                    f"  missing in {name}: {missing}\n"
                    f"  extra in {name}:   {extra}\n"
                    f"Fix: keep en.json + {name}.json key sets identical. "
                    f"Missing keys mean {name} users see raw 'foo.bar' instead "
                    f"of translation (or fall back to English silently); "
                    f"extra keys mean the key is unused (or worse, en users "
                    f"see raw 'foo.bar' because the English fallback chain "
                    f"cannot reach it)."
                )

    def test_all_locales_have_same_type_per_path(self) -> None:
        for name, data in self.locales.items():
            if name == "en":
                continue
            got = _flatten_paths(data)
            for path, ref_type in self.reference_paths.items():
                if path not in got:
                    continue
                got_type = got[path]
                self.assertEqual(
                    ref_type,
                    got_type,
                    msg=(
                        f"Locale {name!r} path {path!r} is {got_type!r} "
                        f"but en.json has {ref_type!r}. Swapping a leaf "
                        f"string for a namespace dict (or vice versa) "
                        f"breaks t() lookups silently — t('foo.bar') "
                        f"either returns undefined if a leaf became a "
                        f"namespace, or overwrites textContent with "
                        f"'[object Object]' if a namespace became a leaf "
                        f"via resolve() taking a wrong branch."
                    ),
                )


class TestPlaceholderParity(unittest.TestCase):
    """If en.json says ``Hello {{name}}``, every other locale MUST also
    include ``{{name}}`` so interpolation produces the same user-visible
    output. A mismatch usually means a translator localized the prose
    but forgot to carry the placeholder (or accidentally introduced a
    new placeholder that has no corresponding ``t()`` call)."""

    @classmethod
    def setUpClass(cls) -> None:
        cls.locales = _load_locales()
        cls.reference_placeholders = _collect_placeholders(cls.locales["en"])

    def test_placeholders_match_reference(self) -> None:
        failures: list[str] = []
        for name, data in self.locales.items():
            if name == "en":
                continue
            got = _collect_placeholders(data)
            for path, ref_set in self.reference_placeholders.items():
                if path not in got:
                    continue  # already reported as a missing key elsewhere
                got_set = got[path]
                if got_set != ref_set:
                    missing = sorted(ref_set - got_set)
                    extra = sorted(got_set - ref_set)
                    failures.append(
                        f"  {name}::{path}: expected placeholders {sorted(ref_set)}, "
                        f"got {sorted(got_set)} (missing={missing}, extra={extra})"
                    )
        if failures:
            self.fail(
                "Placeholder mismatch between locales and en.json:\n"
                + "\n".join(failures)
                + "\nFix: every translation must reference the same "
                "{{placeholder}} names as the English original. Adding a "
                "placeholder only in one locale silently drops the parameter "
                "on that locale (it renders the literal {{name}} in output); "
                "omitting a placeholder means the parameter is never injected."
            )


class TestVSCodeLocalesParity(unittest.TestCase):
    """Same parity checks for ``packages/vscode/locales`` (local pytest mirror of the script)."""

    @classmethod
    def setUpClass(cls) -> None:
        if not VSCODE_LOCALES_DIR.is_dir():
            raise unittest.SkipTest(f"{VSCODE_LOCALES_DIR} not present")
        cls.locales = _load_locales(VSCODE_LOCALES_DIR)
        if "en" not in cls.locales:
            raise unittest.SkipTest("VS Code locale directory missing en.json")
        cls.reference_paths = _flatten_paths(cls.locales["en"])
        cls.reference_placeholders = _collect_placeholders(cls.locales["en"])

    def test_vscode_locales_have_same_key_set(self) -> None:
        ref_keys = set(self.reference_paths)
        for name, data in self.locales.items():
            if name == "en":
                continue
            got = set(_flatten_paths(data))
            missing = sorted(ref_keys - got)
            extra = sorted(got - ref_keys)
            if missing or extra:
                self.fail(
                    f"[VS Code] locale {name!r} drifted from en.json reference.\n"
                    f"  missing in {name}: {missing}\n"
                    f"  extra in {name}:   {extra}"
                )

    def test_vscode_locales_have_same_type_per_path(self) -> None:
        for name, data in self.locales.items():
            if name == "en":
                continue
            got = _flatten_paths(data)
            for path, ref_type in self.reference_paths.items():
                if path not in got:
                    continue
                self.assertEqual(
                    ref_type,
                    got[path],
                    msg=f"[VS Code] {name}.json {path!r} is {got[path]!r} vs en {ref_type!r}",
                )

    def test_vscode_placeholders_match_reference(self) -> None:
        failures: list[str] = []
        for name, data in self.locales.items():
            if name == "en":
                continue
            got = _collect_placeholders(data)
            for path, ref_set in self.reference_placeholders.items():
                if path not in got:
                    continue
                if got[path] != ref_set:
                    missing = sorted(ref_set - got[path])
                    extra = sorted(got[path] - ref_set)
                    failures.append(
                        f"  [VS Code] {name}::{path}: expected {sorted(ref_set)}, "
                        f"got {sorted(got[path])} (missing={missing}, extra={extra})"
                    )
        if failures:
            self.fail(
                "Placeholder mismatch between VS Code locales and en.json:\n"
                + "\n".join(failures)
            )


if __name__ == "__main__":
    unittest.main()
