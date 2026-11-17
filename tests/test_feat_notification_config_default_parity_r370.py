"""通知配置的 TOML schema 与 runtime 模型默认值必须一致。

``NotificationSectionConfig`` (TOML) 与 ``NotificationConfig`` (runtime)
由 bridge code 映射字段名；同名字段的默认值必须等价（含 ``sound_volume``
的 0–100 int 与 0–1 float）。翻译字段见 ``TRANSLATED_FIELDS`` 白名单。

三层检查：两模型可加载；共享字段默认等价；白名单翻译对存在。
"""

from __future__ import annotations

# 翻译字段：TOML 名 ↔ runtime 名（bridge code 处理，不强制 default parity）
TRANSLATED_FIELDS: list[tuple[str, str]] = [
    # (toml_field_name, runtime_field_name)
    ("auto_request_permission", "web_permission_auto_request"),
]


def _equivalent_defaults(toml_val: object, runtime_val: object) -> bool:
    """判断 TOML 默认值与 runtime 默认值是否等价。"""
    if toml_val == runtime_val:
        return True
    # sound_volume: TOML int 0-100, runtime float 0-1
    return (
        isinstance(toml_val, int)
        and isinstance(runtime_val, float)
        and 0 <= toml_val <= 100
        and 0.0 <= runtime_val <= 1.0
        and abs(toml_val / 100.0 - runtime_val) < 1e-9
    )


class TestLayer1AnchorBothModelsLoadable:
    """Layer 1: 两个模型都可加载，``model_fields`` 非空。"""

    def test_runtime_model_loadable(self):
        from ai_intervention_agent.notification_manager import (
            NotificationConfig,
        )

        fields = set(NotificationConfig.model_fields.keys())
        assert len(fields) >= 15, (
            f"NotificationConfig has only {len(fields)} "
            f"fields, expected >= 15 (current ~26)"
        )

    def test_toml_section_model_loadable(self):
        from ai_intervention_agent.shared_types import (
            NotificationSectionConfig,
        )

        fields = set(NotificationSectionConfig.model_fields.keys())
        assert len(fields) >= 15, (
            f"NotificationSectionConfig has only {len(fields)} fields, expected >= 15"
        )


class TestLayer2DefaultParity:
    """Layer 2: 共享字段名的默认值必须等价。"""

    def test_shared_name_field_defaults_match(self, subtests):
        from ai_intervention_agent.notification_manager import (
            NotificationConfig,
        )
        from ai_intervention_agent.shared_types import (
            NotificationSectionConfig,
        )

        runtime_fields = NotificationConfig.model_fields
        toml_fields = NotificationSectionConfig.model_fields
        shared_names = set(runtime_fields.keys()) & set(toml_fields.keys())

        # 至少有 10 个共享字段，否则可能模型被重构，测试假阴性
        assert len(shared_names) >= 10, (
            f"only {len(shared_names)} shared field names "
            f"between Runtime / TOML notification configs — expected "
            f">= 10. Models may have diverged unexpectedly."
        )

        violations: list[str] = []
        for name in sorted(shared_names):
            with subtests.test(field=name):
                rt_def = runtime_fields[name].default
                toml_def = toml_fields[name].default
                if not _equivalent_defaults(toml_def, rt_def):
                    violations.append(
                        f"  {name}: TOML default={toml_def!r}, "
                        f"runtime default={rt_def!r}"
                    )
        if violations:
            raise AssertionError(
                f"{len(violations)} shared-name field(s) have "
                f"divergent defaults:\n"
                + "\n".join(violations)
                + "\nFix: align defaults in both models, or add a "
                "normalization helper to ``_equivalent_defaults()`` "
                "if the divergence is intentional (e.g., unit "
                "conversion like sound_volume int 0-100 ↔ float 0-1)."
            )


class TestLayer3TranslatedFieldWhitelist:
    """Layer 3: 翻译字段白名单必须含既定翻译对，字段必须真实存在。"""

    def test_translated_fields_not_empty(self):
        assert len(TRANSLATED_FIELDS) > 0, (
            "TRANSLATED_FIELDS is empty — should at least "
            "contain web_permission_auto_request ↔ "
            "auto_request_permission pair as evidence the translation "
            "bridge is in active use."
        )

    def test_translated_fields_exist_on_models(self):
        from ai_intervention_agent.notification_manager import (
            NotificationConfig,
        )
        from ai_intervention_agent.shared_types import (
            NotificationSectionConfig,
        )

        runtime_names = set(NotificationConfig.model_fields.keys())
        toml_names = set(NotificationSectionConfig.model_fields.keys())
        for toml_name, runtime_name in TRANSLATED_FIELDS:
            assert toml_name in toml_names, (
                f"translated TOML field {toml_name!r} not on "
                f"NotificationSectionConfig (stale whitelist?)"
            )
            assert runtime_name in runtime_names, (
                f"translated runtime field {runtime_name!r} "
                f"not on NotificationConfig (stale whitelist?)"
            )
