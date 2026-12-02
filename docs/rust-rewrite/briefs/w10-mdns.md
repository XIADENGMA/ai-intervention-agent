# Brief W10: mDNS

Slice name: `mdns`. Branch: `rust-rewrite-mdns`.

## Goal

Port mDNS publishing: the Web UI announces itself on the local network as `<hostname>.local` with an HTTP service record, and it announces again when the network changes. Behavior must match the Python code: when it publishes, what it publishes, which address it picks, how it recovers.

## Python files to port (read in full)

- `web_ui_mdns.py` (the lifecycle: publish, teardown, refresh, the network watcher, the retry and quiet-after-failures logic)
- `web_ui_mdns_utils.py` (hostname normalization, enabled rule for `auto`, interface classification, default route lookup, best address to publish, network snapshots, backoff, `watch_network`)
- The `mdns` settings in `config.toml.default` and in `shared_types.py` (the typed section is in `config/model.rs`, the config worker owns its validation)
- Read the tests under `tests/` that name these modules. They show the intended behavior.

Already done, use them: `pycompat.rs`, `clock.rs`, `config/model.rs` (`MdnsConfig`, `NetworkSecurityConfig` for the bind interface; the config worker is extending them in parallel, read through `ConfigHandle::snapshot()`).

## Rust module you own

`crates/ai-intervention-agent/src/service/mdns/` (create `mod.rs` and files below it). The `service/` directory is shared with the later Web UI process manager. Touch only the `mdns` subdirectory and add one `pub mod mdns;` line.

## Design notes

- Use the `mdns-sd` crate (check its API on docs.rs; verify that it builds on macOS, Linux and Windows) for registration. Use `if-addrs` or `network-interface` for interface listing and `netdev` or an equivalent for the default route, whichever gives the same classification as the Python code (virtual and tunnel interface names, primary interface, physical preference). Check each crate before you pick.
- The Python code runs threads. Use tokio tasks. The watcher polls the network snapshot and a sleep detector (a wall-clock jump compared with the monotonic clock). Take a `Clock` so tests can drive both.
- The registration itself must be behind a trait (`Publisher`) so that tests can record what would be published.

## Tests you must write

1. Vectors for the pure functions: `mdns_enabled`, `normalize_mdns_hostname`, interface name classification, `detect_best_publish_ipv4` over scripted interface tables and default routes, `mdns_auto_refresh`, the backoff, `watch_network` phases over scripted snapshot and clock sequences.
2. A recorder that runs the Python lifecycle with a fake zeroconf and records the exact registration calls (service type, name, port, addresses, properties, server name), unregistrations and rebuilds for scripted network events. Replay in Rust against a fake `Publisher`.
3. One real test that registers with `mdns-sd` on loopback or the local interface and browses it back, marked so that it can be skipped when multicast is not available in the sandbox.

## Out of scope

The Web UI process, the HTTP routes, the config file layer.
