"""重复 TOML 键不得触发默认配置覆盖磁盘文件。

tomlkit 0.14 及更早的重复键抛 KeyAlreadyPresent（TOMLKitError，非 ValueError），0.15 起抛
ParseError（ValueError 加 TOMLKitError）。uvx 每次按范围重新解析，两代都会出现在用户机器上。
_load_config 须把两代都当作无效文件并置位 _on_disk_config_invalid，五条写入路径在置位期间
不得改文件。

矩阵：三种重复写法 × 写入路径、运行中热改文件、合法 TOML 对照、OSError 不置位、
network_security 重复键时只放行本机。
"""

from __future__ import annotations

import logging
import os
import subprocess
import sys
import tomllib
from pathlib import Path
from unittest.mock import patch

import pytest
import tomlkit
from tomlkit.exceptions import KeyAlreadyPresent, ParseError, TOMLKitError

from ai_intervention_agent.config_manager import ConfigManager

GOOD = b"[web_ui]\nport = 18792\n\n[notification]\nsound_volume = 80\n"

FORMS = {
    "a-key-twice-in-one-table": (
        b"[web_ui]\nport = 18792\nport = 18793\n\n[notification]\nsound_volume = 80\n"
    ),
    "a-table-on-top-of-a-value": (
        b"[web_ui]\nport = 18792\n\n[web_ui.port]\nx = 1\n\n"
        b"[notification]\nsound_volume = 80\n"
    ),
    "a-key-twice-in-an-inline-table": (
        b"[web_ui]\nport = 18792\n\n[notification]\nsound_volume = 80\n"
        b"extra = {a = 1, a = 2}\n"
    ),
}

#: ``network_security`` 里的同样三种写法
NETWORK_SECURITY_FORMS = {
    "a-key-twice-in-one-table": (
        b'[network_security]\nbind_interface = "127.0.0.1"\nbind_interface = "0.0.0.0"\n'
    ),
    "a-table-on-top-of-a-value": (
        b'[network_security]\nbind_interface = "127.0.0.1"\n\n'
        b"[network_security.bind_interface]\nx = 1\n"
    ),
    "a-key-twice-in-an-inline-table": (
        b'[network_security]\nbind_interface = "127.0.0.1"\nextra = {a = 1, a = 2}\n'
    ),
}

LOOPBACK = ["127.0.0.0/8", "::1/128"]


def volume(path: Path) -> int:
    return tomllib.loads(path.read_text(encoding="utf-8"))["notification"][
        "sound_volume"
    ]


@pytest.fixture(params=sorted(FORMS))
def form(request: pytest.FixtureRequest) -> str:
    return str(request.param)


@pytest.fixture
def broken_file(form: str, tmp_path: Path) -> Path:
    path = tmp_path / "config.toml"
    path.write_bytes(FORMS[form])
    return path


# ---- A. 前提 --------------------------------------------------------------------------------------


class TestThePremise:
    def test_tomlkit_refuses_each_form_with_its_own_error_family(
        self, form: str
    ) -> None:
        with pytest.raises(TOMLKitError) as caught:
            tomlkit.parse(FORMS[form].decode("utf-8"))

        # 0.14 及更早抛 KeyAlreadyPresent（不是 ValueError），0.15 起抛 ParseError（是 ValueError）
        assert isinstance(caught.value, KeyAlreadyPresent | ParseError)

    @pytest.mark.parametrize(
        "error",
        [KeyAlreadyPresent("port"), ParseError(2, 1, 'Key "port" already exists')],
        ids=["KeyAlreadyPresent", "ParseError"],
    )
    def test_an_error_of_either_tomlkit_generation_leaves_the_file_alone(
        self, error: TOMLKitError, tmp_path: Path
    ) -> None:
        path = tmp_path / "config.toml"
        path.write_bytes(GOOD)

        with patch("tomlkit.parse", side_effect=error):
            manager = ConfigManager(str(path))
        manager.force_save()

        assert manager._on_disk_config_invalid is True
        assert path.read_bytes() == GOOD

    def test_the_file_is_marked_as_unusable_after_it_is_loaded(
        self, broken_file: Path
    ) -> None:
        manager = ConfigManager(str(broken_file))

        assert manager._on_disk_config_invalid is True

    def test_the_load_failure_is_reported(
        self, broken_file: Path, caplog: pytest.LogCaptureFixture
    ) -> None:
        with caplog.at_level(logging.ERROR, logger="ai_intervention_agent"):
            ConfigManager(str(broken_file))

        failed = [r for r in caplog.records if "加载配置文件失败" in r.getMessage()]
        assert failed


# ---- B. 五条写入路径 ------------------------------------------------------------------------------


class TestAFileWithADuplicateKeyIsLeftAlone:
    def test_force_save(self, broken_file: Path) -> None:
        manager = ConfigManager(str(broken_file))
        before = broken_file.read_bytes()

        manager.force_save()

        assert broken_file.read_bytes() == before

    def test_shutdown(self, broken_file: Path) -> None:
        manager = ConfigManager(str(broken_file))
        before = broken_file.read_bytes()

        manager.shutdown()

        assert broken_file.read_bytes() == before

    def test_a_changed_value_is_used_in_memory_but_not_written(
        self, broken_file: Path
    ) -> None:
        manager = ConfigManager(str(broken_file))
        before = broken_file.read_bytes()

        manager.update_section("notification", {"sound_volume": 55})
        manager.force_save()

        assert manager.get_section("notification")["sound_volume"] == 55
        assert broken_file.read_bytes() == before

    def test_the_network_security_save_refuses_instead_of_blanking_the_file(
        self, broken_file: Path
    ) -> None:
        manager = ConfigManager(str(broken_file))
        before = broken_file.read_bytes()
        current = manager.get_network_security_config()

        with pytest.raises(RuntimeError):
            manager.set_network_security_config(current)

        assert broken_file.read_bytes() == before

    def test_the_skip_is_explained_in_the_log(
        self, broken_file: Path, caplog: pytest.LogCaptureFixture
    ) -> None:
        manager = ConfigManager(str(broken_file))
        caplog.clear()

        with caplog.at_level(logging.WARNING, logger="ai_intervention_agent"):
            manager.force_save()

        skipped = [r for r in caplog.records if "已跳过写入" in r.getMessage()]
        assert skipped
        assert str(broken_file) in skipped[0].getMessage()

    def test_a_process_that_only_starts_and_exits(self, broken_file: Path) -> None:
        before = broken_file.read_bytes()
        env = dict(os.environ, AI_INTERVENTION_AGENT_CONFIG_FILE=str(broken_file))

        subprocess.run(
            [
                sys.executable,
                "-c",
                "from ai_intervention_agent.config_manager import config_manager",
            ],
            env=env,
            cwd=broken_file.parent,
            check=True,
            timeout=60,
        )

        assert broken_file.read_bytes() == before


# ---- C. 服务运行中 --------------------------------------------------------------------------------


class TestADuplicateAppearsWhileTheServiceRuns:
    def test_the_users_edit_is_not_overwritten_and_the_old_settings_stay(
        self, form: str, tmp_path: Path
    ) -> None:
        path = tmp_path / "config.toml"
        path.write_bytes(GOOD)
        manager = ConfigManager(str(path))
        path.write_bytes(FORMS[form])
        manager._load_config()

        manager.update_section("notification", {"sound_volume": 55})
        manager.force_save()

        assert path.read_bytes() == FORMS[form]
        # 热重载失败时沿用上一份内存配置；刚改的值在内存里生效
        assert manager.get_section("web_ui")["port"] == 18792
        assert manager.get_section("notification")["sound_volume"] == 55

    def test_saving_resumes_once_the_file_is_fixed(
        self, form: str, tmp_path: Path
    ) -> None:
        path = tmp_path / "config.toml"
        path.write_bytes(GOOD)
        manager = ConfigManager(str(path))
        path.write_bytes(FORMS[form])
        manager._load_config()
        fixed = GOOD.replace(b"18792", b"18800")
        path.write_bytes(fixed)
        manager._load_config()

        assert manager._on_disk_config_invalid is False
        manager.update_section("notification", {"sound_volume": 57})
        manager.force_save()

        saved = tomllib.loads(path.read_text(encoding="utf-8"))
        assert saved["notification"]["sound_volume"] == 57
        assert saved["web_ui"]["port"] == 18800

    def test_a_deleted_file_is_recreated_and_saved_again(
        self, broken_file: Path
    ) -> None:
        manager = ConfigManager(str(broken_file))
        broken_file.unlink()
        manager._load_config()
        assert broken_file.exists()

        manager.update_section("notification", {"sound_volume": 56})
        manager.force_save()

        assert volume(broken_file) == 56


# ---- D. 对照：合法的 TOML 不受影响 ----------------------------------------------------------------

LEGAL = {
    "the-same-key-name-in-different-tables": (
        b"[web_ui]\nport = 18792\n\n[notification]\nsound_volume = 80\nport = 1\n"
    ),
    "an-array-of-tables-repeated": (
        b"[web_ui]\nport = 18792\n\n[notification]\nsound_volume = 80\n\n"
        b'[[extra]]\nname = "a"\n\n[[extra]]\nname = "b"\n'
    ),
}


class TestLegalTomlIsStillUsedAndSaved:
    @pytest.mark.parametrize("name", sorted(LEGAL))
    def test_it_is_loaded_and_a_changed_value_is_written(
        self, name: str, tmp_path: Path
    ) -> None:
        path = tmp_path / "config.toml"
        path.write_bytes(LEGAL[name])
        manager = ConfigManager(str(path))

        assert manager._on_disk_config_invalid is False
        assert manager.get_section("web_ui")["port"] == 18792

        manager.update_section("notification", {"sound_volume": 58})
        manager.force_save()

        assert volume(path) == 58


# ---- E. 分类 --------------------------------------------------------------------------------------


class TestWhichErrorsMarkTheFileAsUnusable:
    @pytest.mark.parametrize(
        "error",
        [KeyAlreadyPresent("x"), TOMLKitError("tomlkit could not read it")],
        ids=["KeyAlreadyPresent", "TOMLKitError"],
    )
    def test_any_tomlkit_error_does_(self, error: Exception, tmp_path: Path) -> None:
        path = tmp_path / "config.toml"
        path.write_bytes(GOOD)
        manager = ConfigManager(str(path))

        with patch.object(manager, "_parse_config_content", side_effect=error):
            manager._load_config()

        assert manager._on_disk_config_invalid is True
        before = path.read_bytes()
        manager.update_section("notification", {"sound_volume": 55})
        manager.force_save()
        assert path.read_bytes() == before

    def test_a_read_error_does_not(self, tmp_path: Path) -> None:
        """读文件时的瞬态 OSError 仍不置位无效标志。"""
        path = tmp_path / "config.toml"
        path.write_bytes(GOOD)
        manager = ConfigManager(str(path))

        with patch(
            "ai_intervention_agent.config_manager.open",
            side_effect=PermissionError("locked by another process"),
            create=True,
        ):
            manager._load_config()

        assert manager._on_disk_config_invalid is False


# ---- F. network_security --------------------------------------------------------------------------


class TestTheNetworkSettingsInsideSuchAFileAreNotOpenedUp:
    @pytest.mark.parametrize("name", sorted(NETWORK_SECURITY_FORMS))
    def test_only_the_own_machine_is_let_in(self, name: str, tmp_path: Path) -> None:
        path = tmp_path / "config.toml"
        path.write_bytes(NETWORK_SECURITY_FORMS[name])
        manager = ConfigManager(str(path))

        settings = manager.get_network_security_config()

        assert settings["bind_interface"] == "127.0.0.1"
        assert settings["allowed_networks"] == LOOPBACK
