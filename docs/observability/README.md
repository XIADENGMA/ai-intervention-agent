# Observability: sample Grafana dashboards

Ready-to-import Grafana JSON for metrics from `GET /api/system/metrics` (implemented in `crates/ai-intervention-agent/src/web/routes/system/metrics.rs`). Use with `GET /api/system/health` for liveness (returns `healthy`, `degraded`, or `unhealthy`; HTTP 503 when `unhealthy`). No check of this server can fail, so it answers `healthy` or `degraded`.

## Quick import

1. Copy `grafana-dashboard.json` to a host that can reach Grafana.
2. **Dashboards** → **New** → **Import** → upload `grafana-dashboard.json`.
3. Select a Prometheus data source that scrapes `/api/system/metrics` on the Web UI (set `metrics_path` in the scrape job; see [configuration.md](../configuration.md)).
4. Import. Dashboard `uid` is `aiia-overview-r220`, title *AI Intervention Agent — Overview*.

Tested on Grafana 10.x (`schemaVersion: 38`); Grafana 11.x upgrades JSON on first save.

## Overview panels

| # | Title | Metric query | Notes |
| --- | --- | --- | --- |
| 1 | SSE Schema Violation Rate | `rate(aiia_sse_schema_violation_total[5m])` | Omitted when `AIIA_SSE_SCHEMA_VALIDATE=off`. Use `absent(...)` to tell “off” from “zero violations”. |
| 2 | API Token Age (Days) | `aiia_token_age_seconds / 86400` | Thresholds 60d / 90d. Omitted when no API token is configured. |
| 3 | SSE Emit Rate by Event Type | `sum by (event_type) (rate(aiia_sse_emit_by_type_total[5m]))` | Sum of `event_type` series should match `rate(aiia_sse_emit_total[5m])`. |
| 4 | SSE emit→deliver Latency | `aiia_sse_emit_to_deliver_ms{quantile="0.5"\|"0.95"}` | Snapshot p50/p95 from a ring buffer (≤512 samples). |
| 5 | SSE Drops Rate — Backpressure + Oversize | `rate(aiia_sse_backpressure_discards_total[5m])` + `rate(aiia_sse_oversize_drops_total[5m])` | Non-zero rates mean slow consumers or oversized events. |
| 6 | Recent ERROR Logs (5 min) | `aiia_recent_errors_5min` | Rolling ERROR/CRITICAL count (yellow at 1, red at 10). |
| 7 | Notification Subsystem — Success Rate + Queue Size | `aiia_notification_delivery_success_rate` + `aiia_notification_queue_size` | Panel uses percent units for success rate (0.0–1.0). |

## Suggested alert rules

```yaml
groups:
  - name: ai-intervention-agent
    rules:
      - alert: AIIA_SSE_SchemaViolationsAppearing
        expr: rate(aiia_sse_schema_violation_total[5m]) > 0
        for: 5m
        labels:
          severity: warning
        annotations:
          summary: "AIIA SSE schema violations detected"
          description: "Emit payloads do not match the event schemas of the server. Check server logs and recent schema changes."

      - alert: AIIA_TokenStaleNinetyDays
        expr: aiia_token_age_seconds > 90 * 86400
        for: 1h
        labels:
          severity: warning
        annotations:
          summary: "AIIA API token is older than 90 days"
          description: "Rotate via config.toml network_security.api_token and api_token_rotated_at. Metric is absent when no token is set."

      - alert: AIIA_RecentErrors
        expr: aiia_recent_errors_5min > 10
        for: 5m
        labels:
          severity: warning
        annotations:
          summary: "AIIA emitting ERROR/CRITICAL logs"
          description: "Inspect GET /api/system/recent-logs or the log of the MCP server and of the Web UI."
```

## CI invariants

`tests/test_grafana_dashboard_invariant_r220.py` checks JSON parse, `schemaVersion` in 38–40, exactly 7 panels, unique non-empty titles, `${DS_PROMETHEUS}` datasources, and that every `aiia_*` name in panel exprs is a metric that `GET /api/system/metrics` writes.

## Notification provider drill-down

`grafana-dashboard-notification-providers.json` (`uid: aiia-notification-providers-r224`) breaks notification metrics down by `provider` label. Use when panel 7 on the overview turns red.

| # | Panel | Query |
| --- | --- | --- |
| 1 | Per-Provider Attempts Rate | `sum by (provider) (rate(aiia_notification_attempts_total[5m]))` |
| 2 | Per-Provider Success Rate | `aiia_notification_success_rate` |
| 3 | Per-Provider Average Latency | `aiia_notification_avg_latency_ms` |
| 4 | Per-Provider Send Duration P95 | `histogram_quantile(0.95, sum by (le, provider) (rate(aiia_notification_send_duration_seconds_bucket[5m])))` |
| 5 | Per-Provider Failure Streak | `aiia_notification_failure_streak` |
| 6 | Per-Provider Success Streak | `aiia_notification_success_streak` |

`tests/test_grafana_dashboard_notif_providers_invariant_r224.py` mirrors the overview metric parity checks and requires `provider` breakdown on each panel.

## See also

- [configuration.md](../configuration.md): `AIIA_SSE_SCHEMA_VALIDATE` and Prometheus scrape setup.
- `crates/ai-intervention-agent/src/web/routes/system/metrics.rs` and `health.rs`: the `/api/system/metrics` and `/api/system/health` routes. `crates/ai-intervention-agent/src/web/prometheus.rs` writes the metric text.
