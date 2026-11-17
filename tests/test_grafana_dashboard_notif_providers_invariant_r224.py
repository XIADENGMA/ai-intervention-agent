"""Grafana per-provider notification dashboard invariant.

Drill-down dashboard alongside the overview: panels break down notification
metrics by ``provider``. Same decay checks as the overview test: JSON shape,
``schemaVersion``, stable UID, panel titles, ``${DS_PROMETHEUS}`` datasources,
every ``aiia_*`` metric in targets must appear in ``system.py``, and README
links in EN and zh-CN.
"""

from __future__ import annotations

import json
import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
DASHBOARD_PATH = (
    REPO_ROOT
    / "docs"
    / "observability"
    / "grafana-dashboard-notification-providers.json"
)
README_EN_PATH = REPO_ROOT / "docs" / "observability" / "README.md"
README_ZH_PATH = REPO_ROOT / "docs" / "observability" / "README.zh-CN.md"
SYSTEM_PY_PATH = (
    REPO_ROOT / "src" / "ai_intervention_agent" / "web_ui_routes" / "system.py"
)


def _load_dashboard() -> dict:
    return json.loads(DASHBOARD_PATH.read_text(encoding="utf-8"))


_AIIA_METRIC_RE = re.compile(r"\baiia_[a-zA-Z0-9_]+\b")


def _extract_aiia_metric_names(text: str) -> set[str]:
    """Strip the histogram `_bucket` / `_sum` / `_count` suffixes so the
    parity check against `system.py` finds the family name actually
    emitted by `_format_prom_histogram_family`."""
    raw = set(_AIIA_METRIC_RE.findall(text))
    out: set[str] = set()
    for m in raw:
        for suffix in ("_bucket", "_sum", "_count"):
            if m.endswith(suffix):
                m = m[: -len(suffix)]
                break
        out.add(m)
    return out


def _collect_panel_target_exprs(panels: list[dict]) -> list[tuple[str, str]]:
    out: list[tuple[str, str]] = []
    for panel in panels:
        title = str(panel.get("title", ""))
        for target in panel.get("targets") or []:
            expr = target.get("expr")
            if isinstance(expr, str) and expr.strip():
                out.append((title, expr))
    return out


class TestDashboardFileExistsAndParses(unittest.TestCase):
    """1. File exists + valid JSON."""

    def test_dashboard_file_exists(self) -> None:
        self.assertTrue(
            DASHBOARD_PATH.is_file(),
            f"dashboard JSON missing: {DASHBOARD_PATH}",
        )

    def test_dashboard_json_parses(self) -> None:
        try:
            data = _load_dashboard()
        except json.JSONDecodeError as exc:
            self.fail(f"dashboard JSON is not valid: {exc}")
        self.assertIsInstance(data, dict)


class TestDashboardIdentity(unittest.TestCase):
    """2 + 3 + 4. schemaVersion range + stable uid + searchable title."""

    SUPPORTED_SCHEMA_VERSIONS = (38, 39, 40)

    def test_schema_version_in_supported_range(self) -> None:
        data = _load_dashboard()
        self.assertIn(data.get("schemaVersion"), self.SUPPORTED_SCHEMA_VERSIONS)

    def test_uid_stable(self) -> None:
        data = _load_dashboard()
        self.assertEqual(data.get("uid"), "aiia-notification-providers-r224")

    def test_title_mentions_project_and_notification(self) -> None:
        data = _load_dashboard()
        title = str(data.get("title", ""))
        for kw in ("AI Intervention Agent", "Notification"):
            with self.subTest(keyword=kw):
                self.assertIn(kw, title)

    def test_datasource_template_variable_declared(self) -> None:
        data = _load_dashboard()
        templating = data.get("templating") or {}
        var_list = templating.get("list") or []
        self.assertTrue(
            any(
                isinstance(v, dict)
                and v.get("name") == "DS_PROMETHEUS"
                and v.get("type") == "datasource"
                for v in var_list
            ),
        )


class TestDashboardPanelLayout(unittest.TestCase):
    """5 + 6 + 7. Panel count + titles + per-panel target sanity."""

    EXPECTED_PANEL_COUNT = 6

    def test_panel_count_locked(self) -> None:
        data = _load_dashboard()
        panels = data.get("panels") or []
        self.assertEqual(
            len(panels),
            self.EXPECTED_PANEL_COUNT,
            (
                f"dashboard panel count drifted: expected "
                f"{self.EXPECTED_PANEL_COUNT}, got {len(panels)}. If "
                "you intentionally added / removed panels, also update "
                "EXPECTED_PANEL_COUNT here."
            ),
        )

    def test_every_panel_has_non_empty_unique_title(self) -> None:
        data = _load_dashboard()
        panels = data.get("panels") or []
        titles: list[str] = []
        for idx, panel in enumerate(panels):
            t = panel.get("title")
            with self.subTest(panel_index=idx):
                self.assertIsInstance(t, str)
                self.assertTrue(t and t.strip())
                titles.append(t)
        self.assertEqual(len(titles), len(set(titles)))

    def test_every_panel_has_at_least_one_target(self) -> None:
        data = _load_dashboard()
        panels = data.get("panels") or []
        for idx, panel in enumerate(panels):
            with self.subTest(panel_index=idx, title=panel.get("title", "")):
                self.assertGreaterEqual(len(panel.get("targets") or []), 1)


class TestDashboardDatasourceBinding(unittest.TestCase):
    def test_all_targets_reference_template_datasource(self) -> None:
        data = _load_dashboard()
        panels = data.get("panels") or []
        for p_idx, panel in enumerate(panels):
            for t_idx, target in enumerate(panel.get("targets") or []):
                with self.subTest(
                    panel=panel.get("title", ""),
                    panel_index=p_idx,
                    target_index=t_idx,
                ):
                    ds = target.get("datasource") or {}
                    self.assertEqual(ds.get("type"), "prometheus")
                    self.assertEqual(ds.get("uid"), "${DS_PROMETHEUS}")


class TestMetricNameParityWithSystemPy(unittest.TestCase):
    """Every ``aiia_*`` metric in panel targets must be produced by system.py.

    Direct match, or ``aiia_notification_`` prefix plus suffix quoted in
    ``_per_provider_field_specs`` dynamic assembly.
    """

    def _metric_is_produced_by_system_py(self, metric: str, system_source: str) -> bool:
        if metric in system_source:
            return True
        if metric.startswith("aiia_notification_"):
            suffix = metric[len("aiia_notification_") :]
            quoted_suffix = '"' + suffix + '"'
            if quoted_suffix in system_source and "aiia_notification_" in system_source:
                return True
        return False

    def test_every_referenced_metric_exists_in_system_py(self) -> None:
        data = _load_dashboard()
        panels = data.get("panels") or []
        exprs = _collect_panel_target_exprs(panels)
        self.assertTrue(exprs)

        per_expr_metrics: dict[str, set[str]] = {}
        for panel_title, expr in exprs:
            metrics = _extract_aiia_metric_names(expr)
            self.assertTrue(
                metrics,
                f"Panel {panel_title!r} expr yielded no aiia_* metric: {expr!r}",
            )
            per_expr_metrics[f"{panel_title} | {expr}"] = metrics

        system_source = SYSTEM_PY_PATH.read_text(encoding="utf-8")
        missing: dict[str, list[str]] = {}
        for label, metrics in per_expr_metrics.items():
            absent = sorted(
                m
                for m in metrics
                if not self._metric_is_produced_by_system_py(m, system_source)
            )
            if absent:
                missing[label] = absent
        if missing:
            details = "\n".join(
                f"  - {lab}: {names}" for lab, names in sorted(missing.items())
            )
            self.fail(
                "dashboard references metric names not produced by "
                "src/ai_intervention_agent/web_ui_routes/system.py — "
                "rename drift or typo. Mismatches:\n" + details
            )


class TestPerProviderBreakdown(unittest.TestCase):
    """9. Each panel drills down by provider. Otherwise we're
    not really a drill-down dashboard but a duplicate of the overview."""

    def test_each_panel_breaks_down_by_provider(self) -> None:
        data = _load_dashboard()
        panels = data.get("panels") or []
        for idx, panel in enumerate(panels):
            with self.subTest(panel_index=idx, title=panel.get("title", "")):
                targets = panel.get("targets") or []
                has_provider_breakdown = False
                for target in targets:
                    expr = target.get("expr", "")
                    legend = target.get("legendFormat", "")
                    if "by (provider" in expr or "{{provider}}" in legend:
                        has_provider_breakdown = True
                        break
                self.assertTrue(
                    has_provider_breakdown,
                    (
                        f"Panel {panel.get('title', '?')} does not appear "
                        "to break down by `provider`. Either the expr "
                        "lacks `sum by (provider)` aggregation or the "
                        "legendFormat lacks `{{provider}}` placeholder. "
                        "Without provider breakdown this dashboard "
                        "duplicates the aggregate-only overview."
                    ),
                )


class TestReadmeCrossReference(unittest.TestCase):
    """10. Both bilingual READMEs must reference the new dashboard file."""

    def test_en_readme_references_dashboard(self) -> None:
        text = README_EN_PATH.read_text(encoding="utf-8")
        self.assertIn(
            "grafana-dashboard-notification-providers.json",
            text,
            (
                "docs/observability/README.md does not reference "
                "the drill-down dashboard filename. Users will "
                "import the overview but never discover the drill-down."
            ),
        )
        self.assertIn(
            "aiia-notification-providers-r224",
            text,
            (
                "docs/observability/README.md does not reference "
                "dashboard uid aiia-notification-providers-r224."
            ),
        )

    def test_zh_readme_references_dashboard(self) -> None:
        text = README_ZH_PATH.read_text(encoding="utf-8")
        self.assertIn(
            "grafana-dashboard-notification-providers.json",
            text,
            "docs/observability/README.zh-CN.md does not reference the drill-down dashboard filename.",
        )
        self.assertIn(
            "aiia-notification-providers-r224",
            text,
            "docs/observability/README.zh-CN.md does not reference dashboard uid aiia-notification-providers-r224.",
        )


if __name__ == "__main__":
    unittest.main()
