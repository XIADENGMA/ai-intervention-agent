"""解析失败的 ``config.toml`` 在自动保存时不得被默认配置覆盖。

加载失败时内存用默认、``_original_content`` 为 None；旧逻辑在 ``force_save``/``shutdown``
会把默认写回磁盘。``_on_disk_config_invalid`` 在解码/解析/校验失败（含 tomlkit
``KeyAlreadyPresent``）时置位，跳过自动写；热重载成功则清除。瞬时 ``OSError`` 读失败不置位。

矩阵：四类坏文件 × 五条写路径字节不变；修好后可写；运行中改坏不盖用户稿；正常文件照常保存。
"""

from __future__ import annotations

import json
import logging
import os
import subprocess
import sys
import tomllib
from pathlib import Path
from unittest.mock import patch

import pytest

from ai_intervention_agent.config_manager import ConfigManager

REPO_ROOT = Path(__file__).resolve().parent.parent
TEMPLATE = REPO_ROOT / "config.toml.default"

VALID = b"[web_ui]\nport = 18792\n\n[notification]\nsound_volume = 80\n"

BROKEN = {
    "syntax-error": b"[web_ui]\nport = 18792\n\n[notification\nsound_volume = = 80\n",
    "binary-garbage": bytes(range(256)) * 4,
    "saved-as-gbk": '[feedback]\nresubmit_prompt = "请立即调用 interactive_feedback"\n'.encode(
        "gbk"
    ),
    "json-not-toml": b'{"web_ui": {"port": 18792}}\n',
}


def volume(path: Path) -> int:
    return tomllib.loads(path.read_text(encoding="utf-8"))["notification"][
        "sound_volume"
    ]


@pytest.fixture(params=sorted(BROKEN))
def broken_file(request: pytest.FixtureRequest, tmp_path: Path) -> Path:
    path = tmp_path / "config.toml"
    path.write_bytes(BROKEN[request.param])
    return path


class TestAnUnparseableFileIsLeftAlone:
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

    def test_a_process_that_exits(self, broken_file: Path) -> None:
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


class TestTheFileIsUsableAgainOnceItIsFixed:
    def test_a_fixed_file_is_saved_again(self, broken_file: Path) -> None:
        manager = ConfigManager(str(broken_file))
        broken_file.write_bytes(VALID)
        manager._load_config()

        manager.update_section("notification", {"sound_volume": 55})
        manager.force_save()

        assert volume(broken_file) == 55
        assert tomllib.loads(broken_file.read_text(encoding="utf-8"))["web_ui"][
            "port"
        ] == (18792)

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


class TestAFileBrokenWhileTheServiceRuns:
    def test_the_users_edit_is_not_overwritten(self, tmp_path: Path) -> None:
        path = tmp_path / "config.toml"
        path.write_bytes(VALID)
        manager = ConfigManager(str(path))
        edited = VALID + b"[oops\nvalue = = =\n"
        path.write_bytes(edited)
        manager._load_config()

        manager.update_section("notification", {"sound_volume": 55})
        manager.force_save()

        assert path.read_bytes() == edited

    def test_saving_resumes_after_the_edit_is_fixed(self, tmp_path: Path) -> None:
        path = tmp_path / "config.toml"
        path.write_bytes(VALID)
        manager = ConfigManager(str(path))
        path.write_bytes(VALID + b"[oops\nvalue = = =\n")
        manager._load_config()
        path.write_bytes(VALID)
        manager._load_config()

        manager.update_section("notification", {"sound_volume": 57})
        manager.force_save()

        assert volume(path) == 57


class TestHealthyFilesAreUnaffected:
    def test_a_changed_value_is_still_written(self, tmp_path: Path) -> None:
        path = tmp_path / "config.toml"
        path.write_bytes(TEMPLATE.read_bytes())
        manager = ConfigManager(str(path))

        manager.update_section("notification", {"sound_volume": 58})
        manager.force_save()

        assert volume(path) == 58


class TestWhatTheGuardLeavesAlone:
    """守卫只管"有内容但解析不了"的文件；下面这些照旧。"""

    def test_a_zero_byte_toml_file_is_filled(self, tmp_path: Path) -> None:
        path = tmp_path / "config.toml"
        path.write_bytes(b"")
        manager = ConfigManager(str(path))

        manager.update_section("notification", {"sound_volume": 59})
        manager.force_save()

        assert volume(path) == 59

    def test_a_zero_byte_json_file_is_filled(self, tmp_path: Path) -> None:
        path = tmp_path / "config.json"
        path.write_bytes(b"")
        manager = ConfigManager(str(path))

        manager.set_network_security_config(manager.get_network_security_config())

        assert "network_security" in json.loads(path.read_text(encoding="utf-8"))

    def test_a_transient_read_error_does_not_block_later_saves(
        self, tmp_path: Path
    ) -> None:
        """读文件时的 OSError 可能只是瞬时的（杀毒软件、另一个进程占着），不能让之后的保存全部作废。"""
        path = tmp_path / "config.toml"
        path.write_bytes(VALID)
        manager = ConfigManager(str(path))

        with patch(
            "ai_intervention_agent.config_manager.open",
            side_effect=PermissionError("locked by another process"),
            create=True,
        ):
            manager._load_config()
        manager.update_section("notification", {"sound_volume": 61})
        manager.force_save()

        assert volume(path) == 61
