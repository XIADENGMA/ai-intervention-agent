# API map: mdns

Python files: `src/ai_intervention_agent/web_ui_mdns.py` and `src/ai_intervention_agent/web_ui_mdns_utils.py`.

Rust module: `ai_intervention_agent::service::mdns`, in `crates/ai-intervention-agent/src/service/mdns/`. The names below are paths inside that module. `mod.rs` re-exports the ones that callers need.

## How the Web UI process uses it

Python starts a thread for the first publish and one for the watcher in `WebFeedbackUI.run()`, and calls `_stop_mdns` in its `finally` block. The Rust equivalent is two calls on one object:

```rust
let lifecycle = Lifecycle::new(host, port, Arc::new(ConfigSource::new(config_handle)));
let mdns = MdnsService::new(lifecycle);
mdns.start();        // after the port is bound: first publish and watcher, as tasks
// ...
mdns.stop().await;   // on the way out: withdraws the record
```

`ConfigSource::with_file(path)` names the config file in the hostname conflict message. Without it that line is left out. `start` and `stop` need a Tokio runtime. `stop` may be called twice, and `start` may follow a `stop`.

Other callers use the pure functions with `&SystemNetwork` as the probe:

| Python caller | Python call | Rust call |
| --- | --- | --- |
| `web_ui_security.py` | `normalize_mdns_hostname(value)` | `utils::normalize_mdns_hostname(&Value)` |
| `server_config.py` | `mdns_enabled(value, host)` | `utils::mdns_enabled(&Value, &str)` |
| `server_config.py` | `normalize_mdns_hostname(value)` | `utils::normalize_mdns_hostname(&Value)` |
| `server_config.py` | `detect_best_publish_ipv4(bind_interface)` | `utils::detect_best_publish_ipv4(&str, &SystemNetwork)` |
| `web_ui.py` (re-exports for tests) | `_get_default_route_ipv4`, `_list_non_loopback_ipv4` | `utils::default_route_ipv4`, `utils::list_non_loopback_ipv4` |

## `web_ui_mdns_utils.py`

| Python | Rust | Notes |
| --- | --- | --- |
| `logger` | dropped | Rust code logs through `tracing` with the module path as the target. |
| `MDNS_DEFAULT_HOSTNAME` | `utils::MDNS_DEFAULT_HOSTNAME` | `&str`. |
| `MDNS_SERVICE_TYPE_HTTP` | `utils::MDNS_SERVICE_TYPE_HTTP` | `&str`. |
| `MDNS_WATCH_INTERVAL_SECONDS` | `utils::MDNS_WATCH_INTERVAL_SECONDS` | `f64`, 3.0. |
| `MDNS_FROZEN_GAP_SECONDS` | `utils::MDNS_FROZEN_GAP_SECONDS` | `f64`, 15.0. |
| `MDNS_MIN_REFRESH_SPACING_SECONDS` | `utils::MDNS_MIN_REFRESH_SPACING_SECONDS` | `f64`, 10.0. |
| `MDNS_RETRY_FIRST_SECONDS` | `utils::MDNS_RETRY_FIRST_SECONDS` | `f64`, 10.0. |
| `MDNS_RETRY_MAX_SECONDS` | `utils::MDNS_RETRY_MAX_SECONDS` | `f64`, 600.0. |
| `MDNS_QUIET_AFTER_FAILURES` | `utils::MDNS_QUIET_AFTER_FAILURES` | `u32`, 6. |
| `MdnsOutcome` | `utils::MdnsOutcome` | Enum `Published`, `Retry`, `Off`. `as_str()` gives the Python word. |
| `MdnsPhase` | `utils::MdnsPhase` | Enum `Published`, `Failed`, `Idle`. `as_str()` gives the Python word. |
| `_MDNS_ON_WORDS`, `_MDNS_OFF_WORDS`, `_LOOPBACK_BIND_HOSTS` | private consts in `utils.rs` | Same members. |
| `mdns_enabled(value, host)` | `utils::mdns_enabled(&Value, &str) -> bool` | Takes any JSON value, because Python pushes the value through `str()`. Vectors cover every JSON type. |
| `normalize_mdns_hostname(value)` | `utils::normalize_mdns_hostname(&Value) -> String` | Only non-empty text gives anything but the default. Strips as Python does. |
| `_BRIDGE_NAME_PREFIXES`, `_TUNNEL_NAME_TOKENS`, `_PRIMARY_NAME_PREFIXES` | private consts in `utils.rs` | Same members, same order. |
| `_MACOS_SYSTEM_INTERFACE`, `_LOOPBACK_NAME` | private `MACOS_SYSTEM_PREFIXES` and `is_prefix_and_digits` | Hand-written, because the regex rules are subtle: `$` matches before a final newline and `\d` is any Unicode decimal digit. |
| `_FAKE_IP_NETWORK` | private `in_fake_ip_network` | `198.18.0.0/15`. |
| `_is_tunnel_or_system_interface(name)` | `utils::is_tunnel_or_system_interface(&str)` | Public so that tests can reach it. |
| `_is_probably_virtual_interface(name)` | `utils::is_probably_virtual_interface(&str)` | Same. |
| `_is_primary_interface(name)` | `utils::is_primary_interface(&str)` | Same. |
| `_get_default_route_ipv4()` | `utils::default_route_ipv4(&dyn NetworkProbe) -> Option<String>` | The UDP connect trick is in `SystemNetwork::route_source`. The filter (loopback, link local, unspecified, not IPv4) is in `default_route_ipv4`. |
| `_list_non_loopback_ipv4(prefer_physical)` | `utils::list_non_loopback_ipv4(&dyn NetworkProbe, bool) -> Vec<String>` | `psutil` becomes `if-addrs` inside `SystemNetwork::cards`. A failed read gives an empty list, as Python does. |
| `_nic_listing_works()` | private `nic_listing_works` | Reads the card list once more, like Python. |
| `detect_best_publish_ipv4(bind_interface)` | `utils::detect_best_publish_ipv4(&str, &dyn NetworkProbe) -> Option<String>` | Same order of reads as Python. |
| `mdns_auto_refresh(value)` | `utils::mdns_auto_refresh(&Value) -> bool` | |
| `NetworkSnapshot` | `utils::NetworkSnapshot { publish_ip: Option<String>, addresses: Vec<String> }` | Equality means "the network did not change". `NetworkSnapshot::take(bind, probe)` builds one. |
| `network_addresses()` | `utils::network_addresses(&dyn NetworkProbe) -> Vec<String>` | Sorted as text. |
| `_Backoff` | `watch::Backoff` | Same fields, public: `retry_at`, `delay`, `failures`, `failed_on`. Methods `new` (the `__init__`), `reset`, `failed`, `waiting`. |
| `watch_network(snapshot, phase, refresh, stop, *, interval, clock, wall_clock)` | `async watch::watch_network(&L: Look, &mut S: Stop, &dyn Clock, interval: f64)` | The three callables become the `Look` trait. `stop` becomes the `Stop` trait. The two clocks become one `Clock` with `monotonic_seconds` and `unix_seconds`. |

## `web_ui_mdns.py`

| Python | Rust | Notes |
| --- | --- | --- |
| `logger` | dropped | See above. |
| `_WATCH_THREAD_JOIN_SECONDS` | private `WATCHER_JOIN` in `lifecycle.rs` | 4 s. The 2 s join of the first publish is `FIRST_PUBLISH_JOIN`. |
| `_REFRESH_REASONS` | `watch::RefreshReason::describe` | `Network`, `Wake`, `Retry`. `as_str` gives the Python word, `describe` gives the text for the log. |
| `get_config()` | `lifecycle::SettingsSource` and `lifecycle::ConfigSource` | The trait is the seam that tests replace. `ConfigSource` reads `config::ConfigHandle`. |
| `MdnsMixin` | `lifecycle::Lifecycle` and `lifecycle::MdnsService` | `Lifecycle` holds the state and the steps. `MdnsService` holds the two tasks. |
| `MdnsMixin._mdns_published_from`, `_mdns_failed_on`, `_mdns_failures`, `_mdns_config_used` | private `State` in `lifecycle.rs` | One `Mutex<State>`. `Lifecycle::view()` returns a read-only `StateView`. |
| `MdnsMixin._mdns_zeroconf`, `_mdns_service_info`, `_mdns_hostname`, `_mdns_publish_ip` | private `Publication` in `lifecycle.rs` | Set and cleared together. |
| `MdnsMixin._mdns_stop`, `_mdns_watch_thread`, `_mdns_thread` | private `Run` in `lifecycle.rs` | Three `StopSignal`s: stop, watcher done, first publish done. |
| `_get_mdns_config()` | `Lifecycle::settings() -> MdnsSettings` | A failed read logs the Python warning and gives empty settings. |
| `_should_enable_mdns(config)` | `Lifecycle::should_enable(&MdnsSettings)` | |
| `_mdns_network_now()` | `Lifecycle::network_now()` | |
| `_mdns_phase()` | `Lifecycle::phase()` | |
| `_start_mdns_if_needed()` | dropped | It only calls `_publish_mdns`. `MdnsService::start` runs `Lifecycle::publish(None)` in a blocking task. |
| `_publish_mdns(config)` | `Lifecycle::publish(Option<&MdnsSettings>) -> MdnsOutcome` | Every log line and printed line keeps the Python text. |
| `_mdns_retry_later(network)` | private `retry_later` | |
| `_mdns_say(log, text, lines, exc_info)` | private `say` | `exc_info` is dropped: `tracing` has no traceback. |
| `_teardown_mdns()` | `Lifecycle::teardown()` | |
| `_refresh_mdns(reason)` | `Lifecycle::refresh(RefreshReason) -> MdnsOutcome` | |
| `_start_mdns_auto_refresh()` | `MdnsService::start_auto_refresh()` | `start` calls it. A caller may call it again, and it does nothing while a watcher runs. |
| `_watch_mdns_network()` | private `run_watcher` | A task, not a thread. It waits for the first publish with a `select!`, not by polling every 0.5 s. |
| `_stop_mdns()` | `MdnsService::stop().await` and `Lifecycle::shut_down()` | Same order and the same waits (2 s, then 4 s). |
| the `zeroconf` import and its failure branch | dropped | `mdns-sd` is linked in, so the dependency cannot be missing. |
| `Zeroconf()` | `publisher::Publisher::open` | `MdnsSdPublisher` is the real one, `fakes::FakePublisher` the test one. |
| `ServiceInfo(...)` and `socket.inet_aton` | `record::ServiceRecord::new(service_name, hostname, publish_ip, port)` | Makes the checks of `zeroconf` in its order: address, instance name, TXT. |
| `zc.register_service(info, allow_name_change=True)` | `publisher::Responder::register` | `NonUniqueNameException` is `RegisterError::NameTaken`. Any other error is `RegisterError::Failed(text)`. |
| `zc.unregister_service(info)` and `zc.close()` | `Responder::unregister` and `Responder::close` | Errors are `CloseError { kind, message }`. `kind` plays the role of the Python exception class name in the two debug lines that print it. |
| `print(...)` of the status lines | `lifecycle::Console` | `StdoutConsole` prints. `fakes::RecordingConsole` records. |
| `socket.inet_aton` leniency (`127.1`, octal parts) | dropped | The address always comes from the strict reader. See `decisions/mdns.tsv`. |

## Settings

| Python | Rust | Notes |
| --- | --- | --- |
| `[mdns] enabled`, `hostname`, `service_name`, `auto_refresh` in `config.toml.default` | `config::MdnsConfig` | Owned by the config slice. `ConfigSource` turns it into `MdnsSettings`. |
| `shared_types.MdnsSectionConfig` | not in this slice | The config layer owns the schema. |
| `web_ui.bind_interface` (the `host` of the mixin) | the `host` argument of `Lifecycle::new` | |
| `MdnsSettings` | `lifecycle::MdnsSettings` | Four loose `serde_json::Value`s, because Python reads them from a dict and pushes them through `str()` and `bool()`. `MdnsSettings::from_object` reads a JSON object. |

## Rust only

| Item | What it is for |
| --- | --- |
| `network::NetworkProbe`, `Card`, `CardAddress`, `Family`, `ProbeError`, `SystemNetwork` | The seam for `psutil.net_if_addrs`, `psutil.net_if_stats` and the route socket. `SystemNetwork` uses `if-addrs` and a UDP socket that sends nothing. |
| `record::RecordError` | The message of the Python exception that `ServiceInfo` raised. |
| `pyrepr::py_repr`, `pyrepr::is_printable` | Python's `repr` of text, which the log lines quote (`{service_name!r}`). |
| `publisher::OpenError`, `RegisterError`, `CloseError` | Typed errors for the seam. |
| `watch::Failure`, `watch::Look`, `watch::Stop`, `watch::StopSignal` | The seams of the watcher, and `threading.Event` as a type. |
| `fakes::ScriptedNetwork`, `FakePublisher`, `ResponderScript`, `RegisterScript`, `PublisherEvent`, `RecordingConsole`, `FakeSettings` | Test doubles. Other slices may use them to test code that starts the service. |
