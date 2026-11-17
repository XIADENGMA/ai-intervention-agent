"""带 UTF-8 BOM 的 ``config.toml`` 应正常加载，不能静默退回默认配置。

Windows 常见来源：旧版记事本「UTF-8」保存、PowerShell ``Set-Content -Encoding UTF8``、批量改配置脚本。
``tomlkit`` 遇到 BOM 会 ``EmptyKeyError``，``_load_config`` 失败时用户写在文件里的端口、提示词、通知设置都不生效。
``get_network_security_config`` 有独立读路径，同样会把访问控制静默换成默认值。

实现用 ``utf-8-sig`` 解码（有 BOM 则剥掉）。覆盖 ``_load_config``、保存校验、``network_security`` 读取和 JSONC 迁移。
未改内容时退出不得因 BOM 差异重写文件；保存后写出无 BOM 的 UTF-8。

矩阵：A 带 BOM 设置生效且无 ERROR；B 无改动时字节不变；C 修改后合法 TOML；
D ``set_network_security_config`` 保留其余段；E 旧 JSON 配置带 BOM 可读；F 无 BOM 行为不变。
"""

from __future__ import annotations

import json
import logging
import os
import re
import subprocess
import sys
import tomllib
from pathlib import Path

import pytest

from ai_intervention_agent.config_manager import ConfigManager

BOM = b"\xef\xbb\xbf"

TEMPLATE = Path(__file__).resolve().parent.parent / "config.toml.default"


def _user_edited_template() -> str:
    """带全部默认键的配置文件（保存时不会被补默认值），再改几个和默认值不同的设置。"""
    text = TEMPLATE.read_text(encoding="utf-8")
    for pattern, replacement in (
        (r"^port = 8080$", "port = 18793"),
        (r"^sound_volume = 80$", "sound_volume = 77"),
        (r'^bind_interface = "127\.0\.0\.1"$', 'bind_interface = "192.168.1.1"'),
        (r"^blocked_ips = \[\]$", 'blocked_ips = ["203.0.113.7"]'),
    ):
        text, count = re.subn(pattern, replacement, text, flags=re.MULTILINE)
        assert count == 1, pattern
    return text


BODY = _user_edited_template()


@pytest.fixture(params=["with-bom", "without-bom"])
def config_path(request: pytest.FixtureRequest, tmp_path: Path) -> Path:
    path = tmp_path / "config.toml"
    prefix = BOM if request.param == "with-bom" else b""
    path.write_bytes(prefix + BODY.encode("utf-8"))
    return path


@pytest.fixture
def bom_path(tmp_path: Path) -> Path:
    path = tmp_path / "config.toml"
    path.write_bytes(BOM + BODY.encode("utf-8"))
    return path


class TestTheFileIsRead:
    """带 / 不带 BOM 的文件读出来的东西一样。"""

    def test_settings_come_from_the_file(self, config_path: Path) -> None:
        manager = ConfigManager(str(config_path))

        assert manager.get_section("web_ui")["port"] == 18793
        assert manager.get_section("notification")["sound_volume"] == 77

    def test_network_security_comes_from_the_file_not_the_defaults(
        self, config_path: Path
    ) -> None:
        manager = ConfigManager(str(config_path))

        network_security = manager.get_network_security_config()

        assert network_security["bind_interface"] == "192.168.1.1"
        assert network_security["blocked_ips"] == ["203.0.113.7"]

    def test_nothing_is_reported_as_an_error(
        self, config_path: Path, caplog: pytest.LogCaptureFixture
    ) -> None:
        with caplog.at_level(logging.WARNING, logger="ai_intervention_agent"):
            manager = ConfigManager(str(config_path))
            manager.get_network_security_config()

        assert [r.getMessage() for r in caplog.records] == []
        assert manager._on_disk_config_invalid is False


class TestTheFileIsNotRewrittenForNothing:
    def test_force_save_leaves_the_bytes_alone(self, config_path: Path) -> None:
        manager = ConfigManager(str(config_path))
        before = config_path.read_bytes()

        manager.force_save()

        assert config_path.read_bytes() == before

    def test_a_process_that_exits(self, config_path: Path) -> None:
        before = config_path.read_bytes()
        env = dict(os.environ, AI_INTERVENTION_AGENT_CONFIG_FILE=str(config_path))

        subprocess.run(
            [
                sys.executable,
                "-c",
                "from ai_intervention_agent.config_manager import config_manager;"
                "config_manager.get_network_security_config()",
            ],
            env=env,
            cwd=config_path.parent,
            check=True,
            timeout=60,
        )

        assert config_path.read_bytes() == before


class TestASavedChange:
    def test_is_written_and_the_rest_is_kept(self, bom_path: Path) -> None:
        manager = ConfigManager(str(bom_path))

        manager.update_section("notification", {"sound_volume": 55})
        manager.force_save()

        saved = tomllib.loads(bom_path.read_text(encoding="utf-8"))
        assert saved["notification"]["sound_volume"] == 55
        assert saved["web_ui"]["port"] == 18793
        assert saved["network_security"]["bind_interface"] == "192.168.1.1"
        assert saved["network_security"]["blocked_ips"] == ["203.0.113.7"]

    def test_network_security_update_keeps_the_other_sections(
        self, bom_path: Path
    ) -> None:
        manager = ConfigManager(str(bom_path))

        manager.update_network_security_config({"blocked_ips": ["203.0.113.8"]})

        saved = tomllib.loads(bom_path.read_text(encoding="utf-8"))
        assert saved["network_security"]["blocked_ips"] == ["203.0.113.8"]
        assert saved["network_security"]["bind_interface"] == "192.168.1.1"
        assert saved["web_ui"]["port"] == 18793
        assert saved["notification"]["sound_volume"] == 77


class TestTheLegacyJsonFormat:
    def test_a_json_file_with_a_bom_is_read(self, tmp_path: Path) -> None:
        path = tmp_path / "config.json"
        path.write_bytes(
            BOM
            + json.dumps(
                {"web_ui": {"port": 18794}, "notification": {"sound_volume": 66}}
            ).encode("utf-8")
        )

        manager = ConfigManager(str(path))

        assert manager.get_section("web_ui")["port"] == 18794
        assert manager.get_section("notification")["sound_volume"] == 66
        assert manager._on_disk_config_invalid is False
