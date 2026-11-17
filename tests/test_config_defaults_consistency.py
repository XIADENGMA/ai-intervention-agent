import tempfile
import unittest
from pathlib import Path

import tomlkit


class TestConfigDefaultsConsistency(unittest.TestCase):
    """默认配置字典的键必须与 ``config.toml.default`` 一致。

    只比较键集合，不比较默认值。
    """

    def _assert_dict_keys_recursive(self, a, b, *, path: str) -> None:
        """递归校验字典键集合一致（结构一致性），避免新增嵌套配置时漏检。"""
        self.assertIsInstance(a, dict, f"{path}: expected dict (defaults)")
        self.assertIsInstance(b, dict, f"{path}: expected dict (template)")

        a_keys = set(a.keys())
        b_keys = set(b.keys())
        if a_keys != b_keys:
            missing_in_defaults = sorted(b_keys - a_keys)
            missing_in_template = sorted(a_keys - b_keys)
            self.fail(
                f"{path}: dict keys mismatch\n"
                f"- missing in defaults: {missing_in_defaults}\n"
                f"- missing in template: {missing_in_template}"
            )

        for key in sorted(a_keys):
            a_val = a[key]
            b_val = b[key]
            next_path = f"{path}.{key}"
            if isinstance(a_val, dict) or isinstance(b_val, dict):
                self._assert_dict_keys_recursive(a_val, b_val, path=next_path)

    def test_default_config_keys_match_template(self):
        from ai_intervention_agent.config_manager import ConfigManager

        repo_root = Path(__file__).resolve().parents[1]
        template_path = repo_root / "config.toml.default"
        self.assertTrue(template_path.exists(), f"missing template: {template_path}")

        template = tomlkit.parse(template_path.read_text(encoding="utf-8")).unwrap()  # type: ignore[union-attr]
        self.assertIsInstance(template, dict)

        with tempfile.TemporaryDirectory() as temp_dir:
            cfg_path = Path(temp_dir) / "config.toml"
            mgr = ConfigManager(str(cfg_path))
            defaults = mgr._get_default_config()

        self._assert_dict_keys_recursive(defaults, template, path="config")
