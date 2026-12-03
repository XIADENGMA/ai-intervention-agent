# 可观测性：Grafana 仪表盘示例

可直接导入的 Grafana JSON，指标来自 `GET /api/system/metrics`（实现见 `crates/ai-intervention-agent/src/web/routes/system/metrics.rs`）。存活探测可用 `GET /api/system/health`（`healthy` / `degraded` / `unhealthy`；`unhealthy` 时 HTTP 503）。这个服务的检查项都不会失败，所以它只回答 `healthy` 或 `degraded`。

## 快速导入

1. 把 `grafana-dashboard.json` 拷到能访问 Grafana 的主机。
2. **Dashboards** → **New** → **Import**，上传 `grafana-dashboard.json`。
3. 选择已在抓取 Web UI `/api/system/metrics` 的 Prometheus 数据源（抓取任务须设置 `metrics_path`，见 [configuration.zh-CN.md](../configuration.zh-CN.md)）。
4. 导入。仪表盘 `uid` 为 `aiia-overview-r220`，标题 *AI Intervention Agent — Overview*。

已在 Grafana 10.x（`schemaVersion: 38`）验证；Grafana 11.x 首次保存会自动升级 schema。

## 概览面板

| # | 面板标题 | 指标查询 | 备注 |
| --- | --- | --- | --- |
| 1 | SSE Schema Violation Rate | `rate(aiia_sse_schema_violation_total[5m])` | `AIIA_SSE_SCHEMA_VALIDATE=off` 时不输出。用 `absent(...)` 区分“未开启”与“零违规”。 |
| 2 | API Token Age (Days) | `aiia_token_age_seconds / 86400` | 阈值 60 天 / 90 天。未配置 token 时不输出。 |
| 3 | SSE Emit Rate by Event Type | `sum by (event_type) (rate(aiia_sse_emit_by_type_total[5m]))` | 各 `event_type` 之和应等于 `rate(aiia_sse_emit_total[5m])`。 |
| 4 | SSE emit→deliver Latency | `aiia_sse_emit_to_deliver_ms{quantile="0.5"\|"0.95"}` | ring buffer（≤512 样本）的 p50/p95 快照。 |
| 5 | SSE Drops Rate — Backpressure + Oversize | `rate(aiia_sse_backpressure_discards_total[5m])` + `rate(aiia_sse_oversize_drops_total[5m])` | 持续非零表示消费者慢或事件过大。 |
| 6 | Recent ERROR Logs (5 min) | `aiia_recent_errors_5min` | 最近 5 分钟 ERROR/CRITICAL 条数（1 黄 / 10 红）。 |
| 7 | Notification Subsystem — Success Rate + Queue Size | `aiia_notification_delivery_success_rate` + `aiia_notification_queue_size` | 成功率面板使用百分单位（0.0–1.0）。 |

## 推荐告警规则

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
          summary: "AIIA SSE schema 违规出现"
          description: "emit 负载不符合服务端的事件 schema。检查服务端日志与近期 schema 变更。"

      - alert: AIIA_TokenStaleNinetyDays
        expr: aiia_token_age_seconds > 90 * 86400
        for: 1h
        labels:
          severity: warning
        annotations:
          summary: "AIIA API token 超过 90 天未轮换"
          description: "在 config.toml 轮换 network_security.api_token 并更新 api_token_rotated_at。未配置 token 时指标不出现。"

      - alert: AIIA_RecentErrors
        expr: aiia_recent_errors_5min > 10
        for: 5m
        labels:
          severity: warning
        annotations:
          summary: "AIIA 正在产生 ERROR/CRITICAL 日志"
          description: "查看 GET /api/system/recent-logs，或 MCP 服务和 Web UI 的日志。"
```

## CI 不变量

`tests/test_grafana_dashboard_invariant_r220.py` 校验 JSON 可解析、`schemaVersion` 在 38–40、恰好 7 个面板、标题非空且唯一、`${DS_PROMETHEUS}` 数据源，以及面板 expr 中的每个 `aiia_*` 名都是 `GET /api/system/metrics` 会输出的指标。

## 通知 provider 钻取

`grafana-dashboard-notification-providers.json`（`uid: aiia-notification-providers-r224`）按 `provider` 标签拆分通知指标。概览第 7 面板变红时使用。

| # | 面板 | 查询 |
| --- | --- | --- |
| 1 | Per-Provider Attempts Rate | `sum by (provider) (rate(aiia_notification_attempts_total[5m]))` |
| 2 | Per-Provider Success Rate | `aiia_notification_success_rate` |
| 3 | Per-Provider Average Latency | `aiia_notification_avg_latency_ms` |
| 4 | Per-Provider Send Duration P95 | `histogram_quantile(0.95, sum by (le, provider) (rate(aiia_notification_send_duration_seconds_bucket[5m])))` |
| 5 | Per-Provider Failure Streak | `aiia_notification_failure_streak` |
| 6 | Per-Provider Success Streak | `aiia_notification_success_streak` |

`tests/test_grafana_dashboard_notif_providers_invariant_r224.py` 沿用概览的指标名对照，并要求每个面板按 `provider` 拆分。

## 相关文档

- [configuration.zh-CN.md](../configuration.zh-CN.md)：`AIIA_SSE_SCHEMA_VALIDATE` 与 Prometheus 抓取配置。
- `crates/ai-intervention-agent/src/web/routes/system/metrics.rs` 与 `health.rs`：`/api/system/metrics` 与 `/api/system/health` 两个路由。`crates/ai-intervention-agent/src/web/prometheus.rs` 写出指标文本。
