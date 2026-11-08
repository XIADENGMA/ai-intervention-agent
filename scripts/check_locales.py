#!/usr/bin/env python3
"""Locale 文件一致性校验：Web UI 和 VS Code 两处的 en.json / zh-CN.json、VS Code
清单文案（``package.nls.json`` 与 zh-cn / zh-tw 两份翻译）的 key 完全对齐，
跨端 ``aiia.*`` namespace 一致。

``check_i18n_locale_parity.py`` 不看清单文案，也不比跨端的 ``aiia.*``，这里补上；
``ci_gate.py`` 两个都跑。也可单独运行：
    uv run python scripts/check_locales.py

退出码
------
- 0：所有 locale 文件键集合一致；跨端 ``aiia.*`` namespace 对齐。
- 1：至少一个一致性问题；逐项输出错误列表。
- 2：配置错误（核心 locale 目录或文件解析后指向不存在的位置）。
  R102 之前这条路径返回 0（silent skip），与 R76 重布局后 R88/R100/
  R101 修过的同款 silent-broken 风险一致；改为 fail-loud 让 reviewer
  立刻看到漂移。
"""

from __future__ import annotations

import json
import sys
from pathlib import Path


def flatten_keys(obj: dict, prefix: str = "") -> set[str]:
    """递归展平 JSON 对象为 dot-separated key 集合。"""
    keys: set[str] = set()
    for k, v in obj.items():
        full_key = f"{prefix}.{k}" if prefix else k
        if isinstance(v, dict):
            keys |= flatten_keys(v, full_key)
        else:
            keys.add(full_key)
    return keys


def check_locale_pair(dir_path: Path, label: str) -> list[str]:
    """校验一对 locale 文件（en.json + zh-CN.json），返回错误列表。"""
    errors: list[str] = []
    en_file = dir_path / "en.json"
    zh_file = dir_path / "zh-CN.json"

    if not en_file.exists():
        errors.append(f"[{label}] 缺少 en.json: {en_file}")
        return errors
    if not zh_file.exists():
        errors.append(f"[{label}] 缺少 zh-CN.json: {zh_file}")
        return errors

    try:
        en_data = json.loads(en_file.read_text(encoding="utf-8"))
        zh_data = json.loads(zh_file.read_text(encoding="utf-8"))
    except json.JSONDecodeError as e:
        errors.append(f"[{label}] JSON 解析失败: {e}")
        return errors

    en_keys = flatten_keys(en_data)
    zh_keys = flatten_keys(zh_data)

    missing_in_zh = sorted(en_keys - zh_keys)
    missing_in_en = sorted(zh_keys - en_keys)

    for key in missing_in_zh:
        errors.append(f"[{label}] zh-CN.json 缺少 key: {key}")
    for key in missing_in_en:
        errors.append(f"[{label}] en.json 缺少 key: {key}")

    return errors


#: 清单字符串（``package.nls*.json``）的翻译文件及其语言名。文件名里的语言标记必须是小写：
#: VS Code 先把界面语言转成小写（``zh-CN`` → ``zh-cn``）再去找 ``package.nls.<语言>.json``，
#: 在区分大小写的文件系统（Linux、Remote-SSH、WSL、容器）上带大写标记的文件名永远找不到
#: （R1072）。繁体中文语言包的语言 id 是 ``zh-tw``（系统语言是 zh-HK、zh-MO、zh-Hant 时
#: VS Code 也映射到它，R1073）。
NLS_TRANSLATIONS: tuple[tuple[str, str], ...] = (
    ("package.nls.zh-cn.json", "zh-CN"),
    ("package.nls.zh-tw.json", "zh-TW"),
)


def check_nls_pair(dir_path: Path) -> list[str]:
    """校验 VS Code package.nls.json 和每一份翻译文件（``NLS_TRANSLATIONS``）的 key 一致。"""
    errors: list[str] = []
    en_file = dir_path / "package.nls.json"
    if not en_file.exists():
        return errors

    try:
        en_keys = set(json.loads(en_file.read_text(encoding="utf-8")).keys())
    except json.JSONDecodeError as e:
        errors.append(f"[package.nls] JSON 解析失败: {e}")
        return errors

    for file_name, label in NLS_TRANSLATIONS:
        translated_file = dir_path / file_name
        if not translated_file.exists():
            continue
        try:
            translated_keys = set(
                json.loads(translated_file.read_text(encoding="utf-8")).keys()
            )
        except json.JSONDecodeError as e:
            errors.append(f"[package.nls] JSON 解析失败: {e}")
            return errors

        for key in sorted(en_keys - translated_keys):
            errors.append(f"[package.nls] {label} 缺少 key: {key}")
        for key in sorted(translated_keys - en_keys):
            errors.append(f"[package.nls] en 缺少 key: {key}（{label} 里有）")

    return errors


def check_cross_platform_aiia_parity(web_dir: Path, vscode_dir: Path) -> list[str]:
    """跨端 ``aiia.*`` namespace 必须在 Web UI 和 VSCode 插件之间完全对齐。"""
    errors: list[str] = []
    for locale in ("en.json", "zh-CN.json"):
        web_file = web_dir / locale
        vscode_file = vscode_dir / locale
        if not web_file.exists() or not vscode_file.exists():
            continue
        try:
            web_data = json.loads(web_file.read_text(encoding="utf-8"))
            vscode_data = json.loads(vscode_file.read_text(encoding="utf-8"))
        except json.JSONDecodeError:
            continue

        web_aiia_block = web_data.get("aiia")
        vscode_aiia_block = vscode_data.get("aiia")
        if not isinstance(web_aiia_block, dict):
            web_aiia_block = {}
        if not isinstance(vscode_aiia_block, dict):
            vscode_aiia_block = {}

        web_aiia_keys = flatten_keys(web_aiia_block, prefix="aiia")
        vscode_aiia_keys = flatten_keys(vscode_aiia_block, prefix="aiia")

        for key in sorted(web_aiia_keys - vscode_aiia_keys):
            errors.append(f"[cross-platform {locale}] VSCode 缺少 aiia.* key: {key}")
        for key in sorted(vscode_aiia_keys - web_aiia_keys):
            errors.append(f"[cross-platform {locale}] Web UI 缺少 aiia.* key: {key}")

    return errors


def main() -> int:
    root = Path(__file__).resolve().parent.parent

    web_locales_dir = root / "src" / "ai_intervention_agent" / "static" / "locales"
    vscode_locales_dir = root / "packages" / "vscode" / "locales"
    vscode_dir = root / "packages" / "vscode"

    required_paths = [
        (web_locales_dir / "en.json", "Web UI 源 locale"),
        (web_locales_dir / "zh-CN.json", "Web UI zh-CN locale"),
        (vscode_locales_dir / "en.json", "VS Code 源 locale"),
        (vscode_locales_dir / "zh-CN.json", "VS Code zh-CN locale"),
        (vscode_dir / "package.nls.json", "VS Code package.nls 源"),
        (vscode_dir / "package.nls.zh-cn.json", "VS Code package.nls zh-CN"),
        (vscode_dir / "package.nls.zh-tw.json", "VS Code package.nls zh-TW"),
    ]
    missing = [(path, label) for path, label in required_paths if not path.exists()]
    if missing:
        print(
            "ERROR: missing required locale resources (configuration drift, "
            "not 'OK' — failing loud per R102, mirrors R88/R100/R101):",
            file=sys.stderr,
        )
        for path, label in missing:
            rel = path.relative_to(root).as_posix()
            print(
                f"  - {label}: {rel}\n    Resolved absolute path: {path}",
                file=sys.stderr,
            )
        print(
            "\nThese resources are project core (i18n source of truth). If a\n"
            "refactor moved them, update the path constants at the top of\n"
            "scripts/check_locales.py (and any matching CI gate).",
            file=sys.stderr,
        )
        return 2

    all_errors: list[str] = []

    locale_dirs = [
        (web_locales_dir, "Web UI"),
        (vscode_locales_dir, "VS Code Plugin"),
    ]

    for dir_path, label in locale_dirs:
        all_errors.extend(check_locale_pair(dir_path, label))

    all_errors.extend(check_nls_pair(vscode_dir))
    all_errors.extend(
        check_cross_platform_aiia_parity(web_locales_dir, vscode_locales_dir)
    )

    if all_errors:
        print(f"❌ 发现 {len(all_errors)} 个 locale 一致性问题：")
        for err in all_errors:
            print(f"  - {err}")
        return 1

    print("✅ Locale 文件一致性检查通过")
    return 0


if __name__ == "__main__":
    sys.exit(main())
