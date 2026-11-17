"""macOS 上 ``~/.config/ai-intervention-agent/`` 遗留配置的发现与迁移。

标准目录为 ``~/Library/Application Support/...``；旧式 XDG 路径仍可能存在。
``find_config_file`` 在 macOS 上探测 legacy：内容一致时备份 legacy；不一致时 warn；
仅 legacy 时迁移；仅标准或皆无则行为不变。Linux 上 ``.config`` 即标准，不 warn。

测试用临时 HOME 与 patch ``platform.system`` / ``Path.home``。
"""

from __future__ import annotations

import logging
import os
import sys
import tempfile
import unittest
from pathlib import Path
from typing import Any
from unittest.mock import patch

REPO_ROOT = Path(__file__).resolve().parent.parent
if str(REPO_ROOT / "src") not in sys.path:
    sys.path.insert(0, str(REPO_ROOT / "src"))


class _R113TestBase(unittest.TestCase):
    """共享 fixture：临时 HOME + monkey-patch ``Path.home`` / ``platform.system``。"""

    def setUp(self) -> None:
        self._tmp = tempfile.TemporaryDirectory()
        self._home = Path(self._tmp.name)
        # macOS 标准路径
        self._mac_standard_dir = (
            self._home / "Library" / "Application Support" / "ai-intervention-agent"
        )
        self._mac_standard_file = self._mac_standard_dir / "config.toml"
        # XDG legacy 路径（macOS 上非标准；Linux 上是标准）
        self._xdg_legacy_dir = self._home / ".config" / "ai-intervention-agent"
        self._xdg_legacy_file = self._xdg_legacy_dir / "config.toml"

        # 强制走"用户模式"分支以避免 dev 模式 cwd 干扰；同时清掉 env override。
        self._env_patcher = patch.dict(
            os.environ,
            {
                "AI_INTERVENTION_AGENT_USER_MODE": "1",
                "AI_INTERVENTION_AGENT_DEV_MODE": "",
                "AI_INTERVENTION_AGENT_CONFIG_FILE": "",
                "XDG_CONFIG_HOME": "",
            },
            clear=False,
        )
        self._env_patcher.start()

    def tearDown(self) -> None:
        self._env_patcher.stop()
        self._tmp.cleanup()

    def _create_standard_config(self, content: str = 'standard = "yes"\n') -> None:
        self._mac_standard_dir.mkdir(parents=True, exist_ok=True)
        self._mac_standard_file.write_text(content)

    def _create_xdg_legacy_config(self, content: str = 'legacy = "yes"\n') -> None:
        self._xdg_legacy_dir.mkdir(parents=True, exist_ok=True)
        self._xdg_legacy_file.write_text(content)

    def _patch_macos_environment(self):
        """patch ``platform.system`` → 'Darwin' + ``Path.home`` → tmp。"""
        return _MacOSPatcher(self._home)

    def _patch_linux_environment(self):
        return _LinuxPatcher(self._home)

    def _patch_windows_environment(self):
        return _WindowsPatcher(self._home)


class _PlatformPatcherBase:
    """Context manager：同时 patch ``platform.system`` + ``Path.home`` + 用户配置目录解析。"""

    _system: str = ""

    def __init__(self, home: Path) -> None:
        self._home = home
        self._patches: list[Any] = []

    def __enter__(self):
        from ai_intervention_agent import config_manager

        # 注：``platform.system()`` 在 config_manager 模块已 import，所以 patch
        # 模块自身命名空间的 platform.system，而不是全局 platform.system，确保
        # find_config_file 内 ``platform.system().lower()`` 看到我们的 fake。
        p1 = patch.object(config_manager.platform, "system", return_value=self._system)
        p1.start()
        self._patches.append(p1)

        p2 = patch.object(Path, "home", return_value=self._home)
        p2.start()
        self._patches.append(p2)

        # platformdirs 也调 platform.system，但它已 import 了真实路径函数；
        # 直接 patch ``user_config_dir`` 让它返回我们 fake home 下的目标路径。
        if self._system == "Darwin":
            fake_user_dir = str(
                self._home / "Library" / "Application Support" / "ai-intervention-agent"
            )
        elif self._system == "Linux":
            fake_user_dir = str(self._home / ".config" / "ai-intervention-agent")
        elif self._system == "Windows":
            fake_user_dir = str(
                self._home / "AppData" / "Roaming" / "ai-intervention-agent"
            )
        else:
            fake_user_dir = str(self._home / "ai-intervention-agent")

        p3 = patch.object(
            config_manager,
            "user_config_dir",
            lambda appname: fake_user_dir,
            create=True,
        )
        p3.start()
        self._patches.append(p3)
        return self

    def __exit__(self, *exc) -> None:
        for p in reversed(self._patches):
            p.stop()
        self._patches.clear()


class _MacOSPatcher(_PlatformPatcherBase):
    _system = "Darwin"


class _LinuxPatcher(_PlatformPatcherBase):
    _system = "Linux"


class _WindowsPatcher(_PlatformPatcherBase):
    _system = "Windows"


class TestMacosLegacyXdgConfigDirR113(_R113TestBase):
    """``_macos_legacy_xdg_config_dir()`` 单元测试。"""

    def test_macos_with_legacy_dir_returns_path(self) -> None:
        from ai_intervention_agent.config_manager import _macos_legacy_xdg_config_dir

        with self._patch_macos_environment():
            self._create_xdg_legacy_config()
            result = _macos_legacy_xdg_config_dir()
            self.assertIsNotNone(result, "macOS + .config/ 存在 → 应返回 Path")
            assert result is not None  # for ty
            self.assertEqual(result, self._xdg_legacy_dir)

    def test_macos_without_legacy_dir_returns_none(self) -> None:
        from ai_intervention_agent.config_manager import _macos_legacy_xdg_config_dir

        with self._patch_macos_environment():
            # 不创建 .config/ai-intervention-agent
            result = _macos_legacy_xdg_config_dir()
            self.assertIsNone(result, "macOS + .config/ 不存在 → 应返回 None")

    def test_linux_returns_none_even_when_dir_exists(self) -> None:
        """Linux 上 ``.config/`` 是 XDG 标准，不属于 legacy 探测。"""
        from ai_intervention_agent.config_manager import _macos_legacy_xdg_config_dir

        with self._patch_linux_environment():
            self._create_xdg_legacy_config()  # Linux 上这是标准位置
            result = _macos_legacy_xdg_config_dir()
            self.assertIsNone(result, "Linux 上 .config/ 不是 legacy 探测范围")

    def test_windows_returns_none(self) -> None:
        from ai_intervention_agent.config_manager import _macos_legacy_xdg_config_dir

        with self._patch_windows_environment():
            result = _macos_legacy_xdg_config_dir()
            self.assertIsNone(result, "Windows 上根本不会有 .config/")

    def test_macos_with_legacy_file_but_not_dir_returns_none(self) -> None:
        """``.config/ai-intervention-agent`` 是文件而非目录的边界情况。"""
        from ai_intervention_agent.config_manager import _macos_legacy_xdg_config_dir

        with self._patch_macos_environment():
            (self._home / ".config").mkdir(parents=True)
            (self._home / ".config" / "ai-intervention-agent").write_text("not a dir")
            result = _macos_legacy_xdg_config_dir()
            self.assertIsNone(
                result, "路径存在但不是目录 → 应返回 None（is_dir() 守卫）"
            )


class TestFindConfigFileMacosLegacyR113(_R113TestBase):
    """``find_config_file`` 在 macOS legacy 布局下的选择。"""

    def test_standard_and_legacy_conflicting_content_uses_standard_warns(
        self,
    ) -> None:
        """场景 1a：标准 + legacy 同时存在且内容不一致 → 用标准路径 + warn。"""
        from ai_intervention_agent.config_manager import find_config_file

        with self._patch_macos_environment():
            self._create_standard_config('standard = "yes"\n')
            self._create_xdg_legacy_config('legacy = "yes"\n')

            with self.assertLogs(
                "ai_intervention_agent.config_manager", level="WARNING"
            ) as cm:
                result = find_config_file()
                # 即使没有 warning 也要至少 emit 一条 info；自定义 logger
                # 模式下 assertLogs 至少需要一条 record，所以补一条 dummy
                logging.getLogger("ai_intervention_agent.config_manager").warning(
                    "[test-only sentinel]"
                )

            self.assertEqual(result, self._mac_standard_file, "应优先用 macOS 标准路径")
            joined = "\n".join(cm.output)
            self.assertIn("非标准 XDG", joined, "warn 应说明非标准 XDG 路径")
            self.assertIn(
                str(self._xdg_legacy_file),
                joined,
                "warn 应说明 legacy 文件具体路径",
            )
            self.assertTrue(
                self._xdg_legacy_file.exists(),
                "内容不一致时不得擅自动 legacy 文件（用户人工取舍）",
            )

    def test_standard_and_legacy_identical_content_retires_legacy(self) -> None:
        """标准与 legacy 内容一致：用标准路径，legacy 重命名为备份。"""
        from ai_intervention_agent.config_manager import find_config_file

        with self._patch_macos_environment():
            same = 'shared = "yes"\n'
            self._create_standard_config(same)
            self._create_xdg_legacy_config(same)

            result = find_config_file()

            self.assertEqual(result, self._mac_standard_file, "应优先用 macOS 标准路径")
            self.assertFalse(
                self._xdg_legacy_file.exists(),
                "内容一致时 legacy 应被自动重命名为备份（消除歧义）",
            )
            backups = list(self._xdg_legacy_dir.glob("config.toml.migrated-*"))
            self.assertEqual(
                len(backups), 1, "legacy 应以 *.migrated-<时间戳> 形式保留备份"
            )
            self.assertEqual(backups[0].read_text(), same, "备份内容必须原样保留")

    def test_only_legacy_exists_auto_migrates_to_standard(self) -> None:
        """仅 legacy：迁移到标准路径后使用标准路径。"""
        from ai_intervention_agent.config_manager import find_config_file

        with self._patch_macos_environment():
            # 仅创建 legacy 路径，不预创建标准路径
            content = 'legacy_only = "yes"\n'
            self._create_xdg_legacy_config(content)

            result = find_config_file()

            self.assertEqual(
                result,
                self._mac_standard_file,
                "应自动迁移到 macOS 标准路径并返回标准路径",
            )
            self.assertTrue(
                self._mac_standard_file.exists(), "标准路径应出现迁移后的配置文件"
            )
            self.assertEqual(
                self._mac_standard_file.read_text(),
                content,
                "迁移后的配置内容必须与 legacy 原文一致",
            )
            self.assertFalse(
                self._xdg_legacy_file.exists(),
                "legacy 原文件应被重命名为备份（避免下次启动再次进入迁移分支）",
            )
            backups = list(self._xdg_legacy_dir.glob("config.toml.migrated-*"))
            self.assertEqual(len(backups), 1, "legacy 应保留 *.migrated-* 备份")

    def test_only_legacy_migration_failure_falls_back_to_legacy(self) -> None:
        """场景 2 降级：自动迁移失败 → 临时采用 legacy + warn 给出 mv 命令。"""
        from ai_intervention_agent import config_manager
        from ai_intervention_agent.config_manager import find_config_file

        with self._patch_macos_environment():
            self._create_xdg_legacy_config('legacy_only = "yes"\n')

            with (
                patch.object(
                    config_manager,
                    "_migrate_legacy_config_to_standard",
                    return_value=None,
                ),
                self.assertLogs(
                    "ai_intervention_agent.config_manager", level="WARNING"
                ) as cm,
            ):
                result = find_config_file()

            self.assertEqual(
                result,
                self._xdg_legacy_file,
                "迁移失败时应降级为临时采用 legacy（零数据丢失优先）",
            )
            joined = "\n".join(cm.output)
            self.assertIn("非标准 XDG", joined)
            self.assertIn("mv ", joined, "降级 warn 应包含 mv 手动迁移命令")
            self.assertIn(
                "Library/Application Support",
                joined,
                "迁移命令目标应是 macOS 标准路径",
            )

    def test_only_standard_exists_no_warn(self) -> None:
        """仅标准路径有配置：不应打 legacy warn。"""
        from ai_intervention_agent.config_manager import find_config_file

        with self._patch_macos_environment():
            self._create_standard_config()
            # 不创建 .config/ai-intervention-agent

            # 捕获 root logger，确认无 legacy warn
            with self.assertLogs(
                "ai_intervention_agent.config_manager", level="INFO"
            ) as cm:
                result = find_config_file()

            self.assertEqual(result, self._mac_standard_file)
            joined = "\n".join(cm.output)
            self.assertNotIn(
                "非标准 XDG", joined, "无 legacy 残留时不应触发非标准 XDG warn"
            )

    def test_neither_exists_returns_standard_path_no_warn(self) -> None:
        """两边都无：返回标准路径供创建默认文件，无 legacy warn。"""
        from ai_intervention_agent.config_manager import find_config_file

        with self._patch_macos_environment():
            with self.assertLogs(
                "ai_intervention_agent.config_manager", level="INFO"
            ) as cm:
                result = find_config_file()

            self.assertEqual(result, self._mac_standard_file)
            joined = "\n".join(cm.output)
            self.assertNotIn("非标准 XDG", joined)

    def test_linux_with_xdg_dir_does_not_emit_r113_warn(self) -> None:
        """Linux 上 ``.config`` 走标准分支，不得出现 macOS legacy warn。"""
        from ai_intervention_agent.config_manager import find_config_file

        with self._patch_linux_environment():
            # Linux 上 .config/ 是标准位置
            self._create_xdg_legacy_config('linux_standard = "yes"\n')

            with self.assertLogs(
                "ai_intervention_agent.config_manager", level="INFO"
            ) as cm:
                result = find_config_file()

            self.assertEqual(
                result,
                self._xdg_legacy_file,
                "Linux 上 .config/ai-intervention-agent/config.toml 是标准路径",
            )
            joined = "\n".join(cm.output)
            for marker in ("非标准 XDG", "自动迁移"):
                self.assertNotIn(
                    marker,
                    joined,
                    "Linux 上不应输出 legacy 迁移 warn（否则误报全部 Linux 用户）",
                )


if __name__ == "__main__":
    unittest.main()
