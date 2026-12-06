# Findings review14b-deepseek

| ID | Severity | Class | Confidence | Where | What is wrong | How I know | Suggested fix |
|---|---|---|---|---|---|---|---|
| F1 | P3 | client | 85% | crates/ai-intervention-agent/src/notify/settings.rs:60-68 vs notification_manager.py:258-266 | Bark warnings are emitted in the wrong place: Rust at Web UI start (`recent-logs` count 2, server.log), Python never in the Web UI (count 0); in `--print-config` the reverse (Python stderr has both, Rust empty). | probe27.py, probe29.py | warn where Python warns |
| F2 | P3 | client | 75% | config/paths.rs:568 vs config_manager.py:376; packaging/pypi/pyproject.toml | Installed wheel has no `config.toml.default` findable by the Rust binary, so `open-config-file/info` lists 1 path, Python lists 2 (template is shipped in the Python package). | probe15.py | ship the template beside the binary |

## Garbage-input differences (probe26.py)
- Content-Length: -1 → Rust 400 empty / oracle 200
- >100 headers → Rust 431 Request Header Fields Too Large (empty) / Werkzeug 431 Too many headers (HTML)
- `GARBAGE` request line → Rust 400 empty / Werkzeug 400 Bad request syntax (HTML)
- HTTP/1.0 request → Rust answers `HTTP/1.1` / Werkzeug `HTTP/1.0`
- reason phrases: Rust `Bad Request`/`Not Found`/`Method Not Allowed`, Werkzeug upper case
- snapshot with NaN in one task → Rust quarantines whole file / Python skips that task (locked by tasks_restore_divergence.rs as D1)
