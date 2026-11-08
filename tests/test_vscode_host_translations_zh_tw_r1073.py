"""R1073 — Traditional Chinese users get the extension host's own texts in Traditional Chinese.

Why this exists
---------------
VS Code itself reads two files for the extension host: ``package.nls.<language>.json`` (the
manifest strings: the title, the commands, the setting descriptions) and
``l10n/bundle.l10n.<language>.json`` (the strings of ``vscode.l10n.t``: the status bar, the host
log lines in the Output panel, the messages of the commands).  R1072 made the Chinese files
findable (``zh-cn``), but only Simplified Chinese existed: a user whose display language is
Traditional Chinese (the language pack id is ``zh-tw``) saw English in all of those places while
the panel itself, which reads the extension's own ``locales/zh-TW.json``, was Traditional.

Measured on VS Code 1.110.0 on a case-sensitive volume with the official Traditional Chinese
language pack (``vscode.env.language`` is ``zh-tw``), through the shipped files:

    without the zh-tw files   ``AI Intervention Agent: Open Panel``
                              ``Failed to open config file: /tmp/x.toml``
    with them                 ``AI Intervention Agent: 打開面板``
                              ``無法打開設定檔：/tmp/x.toml``

Which language tags VS Code looks up for Chinese
------------------------------------------------
The 1.110.0 main bundle maps the *operating system* locale with ``processZhLocale``: ``zh``
followed by ``hans``, ``cn``, ``sg`` or ``my`` becomes ``zh-cn``, every other ``zh...`` (``tw``,
``hk``, ``mo``, ``hant``, nothing at all) becomes ``zh-tw``.  A display language picked from the
installed language packs is already one of those two ids.  Two tags therefore cover every Chinese
language VS Code can resolve, and both need both files.

What this module pins
---------------------
* both host files exist for both Chinese tags, under the exact lower-case names (names are read
  with ``os.listdir``: ``Path.exists()`` cannot tell the spellings apart on macOS);
* the generator variants ``nls`` and ``l10n`` read and write exactly those files and write a plain
  key -> text map, with no ``_meta`` block (VS Code would read it as one more string);
* ``check_locales.py`` checks the Traditional manifest file the way it checks the Simplified one
  (missing keys, extra keys) and refuses to run when the file is gone;
* the release checklist regenerates (checks) every generator variant, host files included.

The text itself (no Simplified-only character, no conversion artefact, the keys and ``{n}``
placeholders of the Simplified file) is pinned by R737, R738 and R1072, which read these files
too; the manifest ``displayName`` by ``test_vscode_displayname_literal_for_ovsx.py``.

Pattern: A (data invariant) + behaviour tests on temporary copies.
"""

from __future__ import annotations

import importlib.util
import io
import json
import os
import sys
from contextlib import redirect_stderr, redirect_stdout
from pathlib import Path
from types import ModuleType
from unittest import mock

import pytest

REPO_ROOT = Path(__file__).resolve().parents[1]
VSCODE_DIR = REPO_ROOT / "packages" / "vscode"
GENERATOR = REPO_ROOT / "scripts" / "gen_zhtw_from_zhcn.py"
CHECK_LOCALES = REPO_ROOT / "scripts" / "check_locales.py"
RELEASE_CHECKLIST = REPO_ROOT / "docs" / "release-checklist.md"

CHINESE_TAGS = ("zh-cn", "zh-tw")


def vscode_chinese_tag(locale: str) -> str:
    """The language tag VS Code 1.110.0 resolves an operating system locale to (``processZhLocale``)."""
    region = locale.lower().split("-")[1] if "-" in locale else ""
    return "zh-cn" if region in {"hans", "cn", "sg", "my"} else "zh-tw"


def _load(path: Path, name: str) -> ModuleType:
    spec = importlib.util.spec_from_file_location(name, path)
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    return module


@pytest.fixture(scope="module")
def gen() -> ModuleType:
    return _load(GENERATOR, "gen_zhtw_from_zhcn_r1073")


@pytest.fixture(scope="module")
def check_locales() -> ModuleType:
    return _load(CHECK_LOCALES, "check_locales_r1073")


# -- the files are there, under the names VS Code looks up --------------------------------------


@pytest.mark.parametrize("tag", CHINESE_TAGS)
def test_each_chinese_language_has_both_host_files(tag: str) -> None:
    assert f"package.nls.{tag}.json" in os.listdir(VSCODE_DIR)
    assert f"bundle.l10n.{tag}.json" in os.listdir(VSCODE_DIR / "l10n")


@pytest.mark.parametrize(
    ("locale", "tag"),
    [
        ("zh", "zh-tw"),
        ("zh-CN", "zh-cn"),
        ("zh-SG", "zh-cn"),
        ("zh-MY", "zh-cn"),
        ("zh-Hans", "zh-cn"),
        ("zh-Hans-CN", "zh-cn"),
        ("zh-TW", "zh-tw"),
        ("zh-HK", "zh-tw"),
        ("zh-MO", "zh-tw"),
        ("zh-Hant", "zh-tw"),
        ("zh-Hant-TW", "zh-tw"),
    ],
)
def test_every_chinese_locale_vscode_resolves_finds_the_files(
    locale: str, tag: str
) -> None:
    assert vscode_chinese_tag(locale) == tag
    assert f"package.nls.{tag}.json" in os.listdir(VSCODE_DIR)
    assert f"bundle.l10n.{tag}.json" in os.listdir(VSCODE_DIR / "l10n")


@pytest.mark.parametrize(
    "path",
    [
        VSCODE_DIR / "package.nls.zh-tw.json",
        VSCODE_DIR / "l10n" / "bundle.l10n.zh-tw.json",
    ],
    ids=lambda path: path.name,
)
def test_a_host_file_is_a_plain_map_of_text_without_a_meta_block(path: Path) -> None:
    data = json.loads(path.read_text(encoding="utf-8"))
    assert isinstance(data, dict) and data
    assert "_meta" not in data
    assert all(isinstance(value, str) and value for value in data.values())


# -- the generator writes them ------------------------------------------------------------------


def test_the_host_variants_read_and_write_the_files_vscode_looks_for(
    gen: ModuleType,
) -> None:
    assert gen._VARIANTS["nls"] == (
        VSCODE_DIR / "package.nls.zh-cn.json",
        VSCODE_DIR / "package.nls.zh-tw.json",
    )
    assert gen._VARIANTS["l10n"] == (
        VSCODE_DIR / "l10n" / "bundle.l10n.zh-cn.json",
        VSCODE_DIR / "l10n" / "bundle.l10n.zh-tw.json",
    )
    assert set(gen._NO_META_VARIANTS) == {"nls", "l10n"}


@pytest.mark.parametrize("variant", ["nls", "l10n"])
def test_a_host_variant_writes_a_plain_map_without_a_meta_block(
    gen: ModuleType,
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    variant: str,
) -> None:
    cn, tw = tmp_path / "cn.json", tmp_path / "tw.json"
    cn.write_text(
        json.dumps(
            {"Open the panel": "打开面板", "Failed to save: {0}": "保存失败：{0}"},
            ensure_ascii=False,
        ),
        encoding="utf-8",
    )
    monkeypatch.setattr(gen, "_VARIANTS", {variant: (cn, tw)})

    assert gen.main(["--variant", variant]) == 0

    assert json.loads(tw.read_text(encoding="utf-8")) == {
        "Open the panel": "打開面板",
        "Failed to save: {0}": "儲存失敗：{0}",
    }
    first = tw.read_bytes()
    assert gen.main(["--variant", variant]) == 0
    assert tw.read_bytes() == first
    assert gen.main(["--variant", variant, "--check"]) == 0


def test_the_page_and_panel_variants_keep_their_meta_block(
    gen: ModuleType, tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    cn, tw = tmp_path / "cn.json", tmp_path / "tw.json"
    cn.write_text(json.dumps({"a": "打开面板"}, ensure_ascii=False), encoding="utf-8")
    monkeypatch.setattr(gen, "_VARIANTS", {"vscode": (cn, tw)})

    assert gen.main(["--variant", "vscode"]) == 0

    assert list(json.loads(tw.read_text(encoding="utf-8"))) == ["_meta", "a"]


def test_the_release_checklist_checks_every_generator_variant() -> None:
    lines = [
        line
        for line in RELEASE_CHECKLIST.read_text(encoding="utf-8").splitlines()
        if "gen_zhtw_from_zhcn.py" in line
    ]
    assert any("--all" in line and "--check" in line for line in lines), lines


# -- check_locales.py reads the Traditional manifest file ---------------------------------------


def _write_manifest_strings(
    directory: Path, english: dict, zh_cn: dict | None, zh_tw: dict | None
) -> None:
    for name, data in (
        ("package.nls.json", english),
        ("package.nls.zh-cn.json", zh_cn),
        ("package.nls.zh-tw.json", zh_tw),
    ):
        if data is not None:
            (directory / name).write_text(
                json.dumps(data, ensure_ascii=False), encoding="utf-8"
            )


def test_check_locales_accepts_matching_manifest_files(
    check_locales: ModuleType, tmp_path: Path
) -> None:
    keys = {"a": "A", "b": "B"}
    _write_manifest_strings(tmp_path, keys, keys, keys)
    assert check_locales.check_nls_pair(tmp_path) == []


@pytest.mark.parametrize(
    ("zh_tw", "expected"),
    [
        ({"a": "甲"}, ["[package.nls] zh-TW 缺少 key: b"]),
        (
            {"a": "甲", "b": "乙", "c": "丙"},
            ["[package.nls] en 缺少 key: c（zh-TW 里有）"],
        ),
        ({}, ["[package.nls] zh-TW 缺少 key: a", "[package.nls] zh-TW 缺少 key: b"]),
    ],
)
def test_check_locales_reports_drift_of_the_traditional_manifest_file(
    check_locales: ModuleType, tmp_path: Path, zh_tw: dict, expected: list[str]
) -> None:
    english = {"a": "A", "b": "B"}
    _write_manifest_strings(tmp_path, english, english, zh_tw)
    assert check_locales.check_nls_pair(tmp_path) == expected


def test_check_locales_keeps_reporting_drift_of_the_simplified_file(
    check_locales: ModuleType, tmp_path: Path
) -> None:
    english = {"a": "A", "b": "B"}
    _write_manifest_strings(tmp_path, english, {"a": "甲"}, english)
    assert check_locales.check_nls_pair(tmp_path) == ["[package.nls] zh-CN 缺少 key: b"]


def test_check_locales_refuses_to_run_without_the_traditional_manifest_file(
    check_locales: ModuleType,
) -> None:
    original_exists = Path.exists

    def fake_exists(path: Path) -> bool:
        return not str(path).endswith("package.nls.zh-tw.json") and original_exists(
            path
        )

    out, err = io.StringIO(), io.StringIO()
    with (
        mock.patch.object(Path, "exists", fake_exists),
        redirect_stdout(out),
        redirect_stderr(err),
    ):
        code = check_locales.main()

    assert code == 2
    assert "VS Code package.nls zh-TW" in err.getvalue()
