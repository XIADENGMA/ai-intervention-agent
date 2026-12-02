# Web core slice: API map

This page maps the request layer of the Python Web UI to its Rust port. The workers who port the `/api/...` routes start here.

- Python: `web_ui_security.py`, `web_ui_auth.py`, `web_ui_routes/auth.py`, `web_ui_routes/_request_body.py`, `web_ui_http.py`, `web_ui_rate_limiter.py`, `text_safety.py`, and the parts of `web_ui.py` that set up the app: the size limits, the error handlers, the CORS and trusted-host setup and `shutdown_server`.
- Rust: `ai_intervention_agent::web` in `crates/ai-intervention-agent/src/web/`. Paths below start at `web` unless they say otherwise.
- Out of scope: the routes (`web/routes/` holds `auth` and `health` only), the event stream, the uploads, mDNS and the config loader. Each has its own slice.

## How to read the Rust side

- There is no Flask app. `web::app(state)` builds an axum `Router` with the pipeline around the routes, and `web::serve(state, listener)` runs it until a signal or `shutdown_server`.
- `AppState` stands for the `WebFeedbackUI` instance, as far as the request layer is concerned. It is `Clone` and holds one `Arc`. It carries the config handle, the clock, the task queue, the notifier, the limiter, the count of wrong tokens, the trusted hosts and the CORS list. Tests build one with `AppState::for_tests()`.
- `g` of Flask is `environ::RequestFacts`. The pipeline builds it once the access check passed and puts it in the request extensions.
- `request` of Flask is `environ::RequestView`. It holds what Werkzeug's `environ` holds. A header value is latin-1 text. A header name with an underscore is gone. A header that came twice is joined with a comma. The path is decoded.
- Time comes from a `Clock`. The limiter, the sign-in counter and the TLS hint read it. A test moves a `ManualClock`.
- The configuration is read for each request through `AppState::config` (`ConfigHandle::snapshot()`). Only the access list keeps a copy, and it is rebuilt when the configuration changes.
- A Python log line becomes a `tracing` event. The texts are English. No client reads them.
- A Python check that returns `None` to pass and a `Response` to refuse becomes a function that returns `Option<Response>`.
- A name that starts with an underscore in Python is private in Rust unless the table gives a path.
- A constructor (`__init__`) is part of the row of its class.

## `web_ui_security.py`

### Module level

| Python | Rust | Notes |
| --- | --- | --- |
| `logger` | `tracing` macros | |
| `_WILDCARD_BIND_HOSTS`, `_LOOPBACK_TRUSTED_HOSTS` | private consts in `hosts.rs` | |
| `_DEFAULT_ALLOWED_NETWORKS`, `LOOPBACK_ALLOWED_NETWORKS` | `access::LOOPBACK_ALLOWED_NETWORKS` | The validators of `web_ui_validators.py` own the second name. The two loopback networks. |
| `_MISSING_CSP_NONCE`, `_MISSING_APP_CONFIG` | dropped | Sentinels for `getattr` on `g` and on `app.config`. The nonce is a request extension and there is no app config. |
| `_normalize_trusted_host_candidate` | `hosts::normalize_trusted_host_candidate(&str) -> Option<String>` | A value that is not a string cannot be passed. `str.isdigit` is `hosts::is_digit`. |
| `_address_as_host` | private `hosts::address_as_host` | |
| `this_computer_hosts()` | `hosts::this_computer_hosts(&dyn NetworkCards) -> Vec<String>` | The cards are an argument. `SystemCards` reads them with `if-addrs`. `FixedCards` is for tests. |
| `is_network_card_address(value)` | `hosts::is_network_card_address(&str, &dyn NetworkCards) -> bool` | |
| `TrustedHosts(names, this_computer=)` | `hosts::TrustedHosts::new(names, this_computer, cards) -> Option<Self>` | `None` for an empty list, where Python raises `ValueError`. `names()` and `this_computer()` read the fields. |
| `TrustedHosts.__iter__`, `__contains__`, `__len__`, `__bool__`, `__eq__`, `__repr__` | private `any_entry`, `Debug` | `host_is_trusted` walks the names, then the cards. The cards are read only after the fixed names did not match, as Werkzeug stops at the first match. |
| `build_trusted_hosts(*, host, mdns_hostname, external_base_url, configured_trusted_hosts)` | `hosts::build_trusted_hosts(host, mdns_hostname, external_base_url, configured, cards) -> TrustedHosts` | Pass `hosts::MDNS_DEFAULT_HOSTNAME` where Python passes `None`. `AppState::with_parts` calls it. |
| `_SAFE_HTTP_METHODS`, `_STATE_CONSUMING_GET_PATHS` | `origin::STATE_CONSUMING_GET_PATHS`, inline in `may_change_state` | |
| `_may_change_state(method, path)` | `origin::may_change_state` | |
| `_origin_parts(value)` | `origin::origin_parts(&str) -> Option<(String, String)>` | Uses the port of `urlsplit` in `urlsplit.rs`, with its `ValueError` cases. |
| `_origin_is_allowed` | private in `origin.rs` | |
| `is_cross_origin_write(*, method, origin, fetch_site, host, allowed_origins, path)` | `origin::is_cross_origin_write` | `re.Pattern` entries are `AllowedOrigin::Prefix`. The only pattern in use is `^vscode-webview://`. |
| `_bracketed_address`, `_host_is_trusted_with_ipv6`, `_WERKZEUG_HOST_CHECK`, `ensure_ipv6_trusted_hosts_support()` | `hosts::host_is_trusted(&str, &TrustedHosts)` | The wrapper is built in. Nothing is patched. `hosts::get_host` is Werkzeug's `get_host` for `http`. `UntrustedHost::description()` is the text of the `400`. |
| `get_config()` | `AppState::config` | |

### `SecurityMixin`

| Python | Rust | Notes |
| --- | --- | --- |
| `_CSP_PREFIX`, `_CSP_SUFFIX`, `_build_csp_header(nonce)` | `headers::csp(&str) -> String` | |
| `setup_security_headers` | `pipeline::app`, `pipeline::Pipeline` | The four hooks below become steps of one pipeline. See "How a route plugs in". |
| `_inject_csp_nonce` (context processor) | dropped | The page renderers take the nonce as an argument: `pages::render_not_found`, `pages::SignInPage`. |
| `check_ip_and_generate_nonce` | private `Pipeline::before_request` | Access check, then `headers::new_nonce`, the connection address and the hidden-visitor flag. The result is `RequestFacts`. A refused client gets no nonce. |
| `reject_cross_origin_writes` | `guard::reject_cross_origin_writes(&AppState, &RequestView, &Result<String, UntrustedHost>) -> Option<Response>` | The body is written like `json.dumps`, not like `jsonify`. |
| `add_security_headers` | `headers::add_security_headers(&mut Response, nonce, &RequestView)` | Includes the cache policy of the static paths. |
| the `TESTING` branch and `_ensure_base_config_runtime_hooks_registered()` | dropped | It registers the hot-reload callbacks. The access list follows the config through `Shared::access_policy`. The SSE event for a config change belongs to the SSE slice. |
| `_allowed_write_origins` | `origin::allowed_write_origins(host, port, external_base_urls) -> Vec<AllowedOrigin>` | `guard::reject_cross_origin_writes` passes the two `external_base_url` values: the command line and the live setting. |
| `_get_csp_nonce` | `headers::Nonce` extension, `RequestFacts::csp_nonce` | Outside a request, call `headers::new_nonce()`. |
| `_load_network_security_config`, `_ensure_network_security_config_loaded` | `Shared::access_policy() -> Arc<AccessPolicy>`, `AccessPolicy::from_config` | The list is built on first use and again when the configuration changes. `settings::load` is the fail-closed loader: a file that cannot be read leaves this computer only. |
| `_normalize_addr` | `net::PyIp::parse(..)` then `unmapped()` | `PyIp` follows `ipaddress` of CPython 3.13. |
| `_is_ip_allowed` | `AccessPolicy::is_ip_allowed(&str) -> bool` | |
| `_parse_forwarded_for(header, hops)` | `access::parse_forwarded_for(&str, u8) -> String` | |
| `_should_trust_forwarded_for` | `access::should_trust_forwarded_for(&str)` | |
| `_trusted_proxy_hops` | `AccessPolicy::trusted_proxy_hops() -> u8` | Before the first load, `Shared::trusted_proxy_hops_so_far()` gives the default 1, as Python does for the limiter. |
| `_get_request_client_ip(environ)` | `access::request_client_ip(remote_addr, forwarded_for, hops) -> String` | |
| `_current_client_ip`, `g.client_ip` | `RequestFacts::client_ip` | `headers::ClientIp(IpAddr)` is the same address as an `IpAddr`, when it parses. |
| `_connection_ip`, `g.connection_ip` | `RequestFacts::connection_ip` | |
| `_proxy_says_https` | `access::proxy_says_https(connection_ip, hops, forwarded_proto) -> bool` | |
| `_proxy_hides_the_visitor`, `g.visitor_is_hidden` | `access::proxy_hides_the_visitor(..)`, `RequestFacts::visitor_is_hidden` | The pipeline writes the warning once per process. |

Also ported from `web_ui_validators.py`, because the checks above call them: `access::DEFAULT_TRUSTED_PROXY_HOPS`, `access::MAX_TRUSTED_PROXY_HOPS`, `access::validate_trusted_proxy_hops`, `access::validate_allowed_networks`, `access::normalize_ip_entries`. `net::canonical_ip_entry` is `_canonical_ip_entry`.

## `web_ui_auth.py`

| Python | Rust | Notes |
| --- | --- | --- |
| `TOKEN_HEADER`, `SIGN_IN_PATH`, `SESSION_COOKIE_PREFIX`, `SESSION_SECONDS`, `MIN_TOKEN_LENGTH`, `MAX_FAILURES`, `FAILURE_WINDOW_SECONDS`, `MAX_TRACKED_CLIENTS` | the same names in `auth::` | `MIN_TOKEN_LENGTH` counts characters. |
| `PUBLIC_PATH_PREFIXES`, `PUBLIC_PATHS` | `auth::PUBLIC_PATH_PREFIXES`, `auth::PUBLIC_PATHS` | Arrays of seven. |
| `_SESSION_MESSAGE` | private `auth::SESSION_MESSAGE` | |
| (`MAX_TOKEN_LENGTH` and `_clean_api_token` of `config_manager.py`) | `auth::MAX_TOKEN_LENGTH`, `auth::clean_api_token(&str) -> String` | Not in this file. The configuration cuts a token at 256 characters and drops one under 16. `settings::parse` applies it. The config slice takes it over. |
| `session_cookie_name(port)` | `auth::session_cookie_name(u16)` | |
| `is_loopback_address` | `access::is_loopback_address(&str)` | |
| `bind_host_is_loopback`, `bind_host_is_wildcard` | `access::bind_host_is_loopback`, `access::bind_host_is_wildcard` | The `lru_cache` is dropped. |
| `is_public_path` | `auth::is_public_path` | |
| `FORWARDING_HEADERS`, `FORWARDING_HEADER_PREFIX`, `carries_forwarding_headers(names)` | `access::carries_forwarding_headers(impl IntoIterator<Item = &str>)` | The two constants are inline. |
| `HeaderSource` | dropped | A protocol for a `get` method. |
| `extract_presented_token(headers)` | `auth::extract_presented_token(Option<&str>, Option<&str>) -> String` | Pass the `Authorization` value and the `X-API-Token` value. |
| `configured_api_token(get_config)` | `guard::configured_api_token(&AppState) -> String` | Reads the live configuration. |
| `token_header_for`, `token_header_for_host`, `add_token_to_request`, `add_token_to_request_async` | `mcp::web_client::token_for_host(host, token) -> Option<String>` | The client side of the wall. The MCP slice owns it. One function serves the sync and the async hook. |
| `_same_bytes` | private `auth::same_bytes` | `subtle::ConstantTimeEq`. A token that is empty or shorter than 16 characters matches nothing. |
| `token_matches(configured, presented)` | `auth::token_matches` | The presented text is latin-1. A character above U+00FF matches nothing. |
| `typed_token_matches(configured, typed)` | `auth::typed_token_matches` | The typed text is stripped and compared as UTF-8. |
| `session_cookie_value(token)` | `auth::session_cookie_value` | HMAC-SHA256 of a fixed text, hex. The `lru_cache` is dropped. |
| `session_cookie_matches` | `auth::session_cookie_matches` | |
| `credentials_match` | `auth::credentials_match` | |
| `SignInFailures(max_failures, window_seconds, clock)` | `auth::SignInFailures::new(clock)`, `with_limits(max_failures, window_seconds, max_tracked, clock)` | The clock is a `Clock`. |
| `SignInFailures.wait_seconds`, `record_failure`, `clear` | the same names | `&self`. A `Mutex` guards the table. |
| `SignInFailures._recent`, `_make_room` | private | |

## `web_ui_routes/auth.py`

| Python | Rust | Notes |
| --- | --- | --- |
| `logger` | `tracing` macros | |
| `_REFUSALS`, `_NOT_SET_ON_EVERY_ADDRESS`, `_NOT_SET_ON_ONE_ADDRESS` | private consts in `guard.rs` | The texts are the Python texts. |
| `refuse(error, *, host, port, wait_seconds)` | `guard::refuse(&AppState, &RequestView, csp_nonce, Refusal, wait_seconds: u64) -> Response` | `Refusal::{TokenRequired, InvalidToken, TooManyAttempts, TokenNotConfigured}`. `code()` gives the `error` text. |
| `AuthRoutesMixin._remote_clients_need_token` | `guard::remote_clients_need_token(&AppState)` | |
| `_client_is_on_this_computer(client)` | `guard::client_is_on_this_computer(&AppState, &RequestView, &RequestFacts, client)` | |
| `_configured_api_token` | `guard::configured_api_token` | |
| `_check_token_wall_at_startup` | `guard::token_wall_notice(host, port, token_is_set) -> Option<(NoticeLevel, String)>`, `guard::announce_token_wall(&AppState)` | `serve` calls the second one. The text is English. |
| `_wait_for(client)` | `guard::wait_for(&AppState, client) -> u64` | Whole seconds, rounded up. |
| `_check_remote_client(client)` | `guard::check_remote_client(&AppState, &RequestView, &RequestFacts, client) -> Option<Response>` | |
| `_open_stream_guard()` | `guard::open_stream_guard(&AppState, &RequestView, &RequestFacts) -> Option<StreamGuard>` | The closure is `StreamGuard::may_continue()`. It reads the token again on each call. Call it before each send of a stream. |
| `_setup_auth_routes`: `_sign_in_failures` | `Shared::sign_in_failures` | |
| `require_token_from_remote_clients` | `guard::token_wall(&AppState, &RequestView, &RequestFacts) -> Option<Response>` | `OPTIONS` and the public paths pass. |
| `sign_in` (`POST /api/session`) | `routes::auth::routes()` | The limit is `Policy::Per("30 per minute")`. The OpenAPI text of the docstring is dropped with Swagger. |

## `web_ui_routes/_request_body.py`

| Python | Rust | Notes |
| --- | --- | --- |
| `MAX_JSON_NESTING` | `json::MAX_JSON_NESTING` | 32. |
| `MAX_TEXT_FIELD_BYTES` | `body::MAX_TEXT_FIELD_BYTES` | 500 000. |
| `json_nesting_exceeds(value, limit)` | `json::json_nesting_exceeds(&Value, usize) -> bool` | An explicit stack, as in Python. |
| `loads_bounded(s)` | `json::loads_bounded(&[u8])`, `json::loads_bounded_str(&str)` | Decodes like `json.loads` (BOM, UTF-16, UTF-32), cleans lone surrogates, refuses deep nesting. Decision D1 applies. |
| `BoundedJSONProvider` | dropped | The provider made `request.get_json()` use `loads_bounded`. The extractors call it directly. |
| `InvalidRequestBody(error, message)`, `.get_response()` | `body::InvalidRequestBody { error, message }` | `IntoResponse` replaces `get_response`: 400 JSON `{status, error, message}`. |
| `require_json_object()` | `body::RequiredJsonObject` | An axum extractor. `invalid_json` for a body that is not JSON or the wrong `Content-Type`, `invalid_body` for JSON that is not an object. A body over the limit stays a 413. |
| `optional_json_object()` | `body::OptionalJsonObject` | An empty map for anything unusable. A 413 stays a 413. |
| `fields_that_are_not_text(**values)` | `body::fields_that_are_not_text(&[(&str, Option<&Value>)]) -> Vec<String>` | `null` counts as absent. |
| `normalize_line_breaks(text)` | `body::normalize_line_breaks` | |
| `invalid_value_response(fields)` | `body::invalid_value_response(&[String], lang) -> Response` | The message comes from the key `notify.invalidFieldValue`. |
| `_format_byte_count(value)` | `body::format_byte_count(Option<u64>)` | `None` is the infinity sign. |
| `request_too_large_response(exc)` | `body::request_too_large_response(path, content_length, lang) -> Response` | JSON 413 below `/api/`, the Werkzeug page elsewhere. |
| (`request.get_data()` with `MAX_CONTENT_LENGTH`) | `body::read_body(Body, Option<u64>) -> Result<Vec<u8>, BodyError>` | Refuses a `Content-Length` over the limit without reading. |
| (`request.is_json`) | `body::is_json_content_type(Option<&str>)` | |
| (the language of `msg`) | `body::request_lang(&Request) -> &'static str` | `Accept-Language`, then the `web_ui.language` setting, then English. |

## `text_safety.py`

| Python | Rust | Notes |
| --- | --- | --- |
| `REPLACEMENT_CHARACTER` | `json::REPLACEMENT_CHARACTER` | |
| `_LONE_SURROGATE`, `_clean`, `_entries`, `_clean_keys` | private | A Rust `String` cannot hold a lone surrogate, so the cleaning happens while the text is read. |
| `scrub_lone_surrogates(value)` | `json::scrub_lone_surrogates_in_json_text`, `json::clean_code_points(&[u32])`, `json::decode_json_bytes` | No function walks a parsed value, because a `serde_json::Value` cannot hold a surrogate. Duplicate keys that the cleaning makes equal keep the first position and the last value, as in Python. Form and query text is decoded with replacement. |

## `web_ui_http.py`

| Python | Rust | Notes |
| --- | --- | --- |
| `__all__`, `logger` | dropped, `tracing` macros | |
| `TLS_HANDSHAKE` | `tls::TLS_HANDSHAKE: u8` | 0x16. |
| `_SAY_AGAIN_AFTER_SECONDS` | `tls::SAY_AGAIN_AFTER_SECONDS` | |
| `_said_at`, `_said_lock`, `_time_to_say(now)` | `tls::HintGate::new(clock)`, `HintGate::time_to_say()` | The state is per listener, not a module global. |
| `TlsAwareRequestHandler.handle`, `_client_starts_a_tls_handshake`, `_turn_the_tls_client_away` | `tls::vet(listener, clock) -> io::Result<VettedListener>` | The listener looks at the first byte of each connection with a peek. A handshake is closed and gets one line in the log at most every 10 minutes. `serve` calls it. The Rust server never terminates TLS, so the `ssl_context` exception of Python has no counterpart. |

## `web_ui_rate_limiter.py`

| Python | Rust | Notes |
| --- | --- | --- |
| `logger` | `tracing` macros | |
| `_LIMIT_SECONDS`, `_parse_limit`, `_LimitSpec`, `_limit_period_seconds` | private `limiter::parse`, `Spec` | `parse` returns `None` where Python raises `ValueError`. `limited` panics for such a text, so a typo stops the start as it does in Python. The `lru_cache` is dropped. |
| `_DecoratedCallable`, `WebUiLimiterProtocol` | dropped | `Policy` and `limited` replace the decorator protocol. There is no `enabled` switch. |
| `_LimitDecision` | `limiter::Decision { allowed, limit, remaining, reset_at, retry_after }` | |
| `_is_more_limiting` | `Decision::more_limiting_than` | |
| `WebUiRateLimiter(app, default_limits, headers_enabled, client_ip)` | `limiter::Limiter::new()` | The default limits are `60 per minute` and `10 per second`. The headers are always on. The client name is `RequestFacts::limiter_key`. |
| `_aiia_apply_default_rate_limits` | `Pipeline::before_request` | Runs for a route with `Policy::Default`. |
| `_aiia_add_rate_limit_headers` | `headers::add_rate_limit_headers(&mut Response, Option<Decision>)` | |
| `limit(text)` | `limiter::limited(route, Policy::Per(text))` | The text is `&'static str`. |
| `exempt(func)` | `limiter::limited(route, Policy::Exempt)` | A route built without `limited` counts as `Policy::Default`. |
| `_client_key` | `RequestFacts::limiter_key` | The client address, or the connection address, or `"unknown"`. |
| `_check_limits(specs, scope=)` | `Limiter::check(scope, client, policy, now) -> Option<Decision>` | Each call of `limited` opens a scope, as each Flask endpoint is one. |
| `_prune_expired_buckets` | inside `check` | |
| `jsonify({"error": "rate_limit_exceeded"}), 429` | `limiter::too_many_requests()` | |

## `web_ui.py`

| Python | Rust | Notes |
| --- | --- | --- |
| `app.config["MAX_CONTENT_LENGTH"]` | `body::MAX_CONTENT_LENGTH` | 105 906 176: `MAX_TOTAL_UPLOAD_BYTES` plus 1 MiB. `MAX_TOTAL_UPLOAD_BYTES` is a copy of `_upload_helpers.py`. The uploads slice owns the original. |
| `app.config["MAX_FORM_MEMORY_SIZE"]` | `body::MAX_FORM_MEMORY_SIZE` | 500 000. The multipart reader of the uploads slice enforces it. This slice only names it in the 413 message. |
| Flask default `MAX_FORM_PARTS` | `body::MAX_FORM_PARTS` | 1000. |
| `app.json = BoundedJSONProvider(app)` | see `_request_body.py` | |
| `build_trusted_hosts` into `TRUSTED_HOSTS` | `AppState::with_parts` fills `Shared::trusted_hosts` | Fixed at start. |
| `CORS(app, origins=[...], supports_credentials=False)` | `cors::Cors::new(host, port)`, `Cors::headers(&CorsRequest) -> Vec<(&'static str, String)>` | A port of Flask-CORS 6.0.5. `headers::add_cors_headers` writes the result. |
| `_write_origin_allowlist` | `origin::allowed_write_origins` | |
| `Compress(app)` | `headers::add_vary_accept_encoding` | Only the `Vary` line. The body is not compressed. See Quirks. |
| `WebUiRateLimiter(...)` | `Shared::limiter` | |
| `ensure_ipv6_trusted_hosts_support()` | `hosts::host_is_trusted` | See `web_ui_security.py`. |
| `ensure_bind_without_reverse_dns`, `_server_bind_without_reverse_dns`, `_WERKZEUG_SERVER_BIND` | dropped | Tokio binds without a reverse lookup. |
| `keep_stdio_from_raising` | dropped | `tracing` writes bytes. No encoding error exists. |
| `handle_template_not_found` | dropped | The templates are compiled into the binary. |
| `handle_agent_error` | `errors::AgentError` | Implements `IntoResponse`. 404 for `not_found`, 400 for `validation`, 504 for `timeout`, else 500. |
| `register_error_handler(RequestEntityTooLarge, ...)` | `body::request_too_large_response` | The body extractors call it. |
| `wants_json_error` | `errors::wants_json_error(path, accept)` | Built on `accept::best_mimetype`, a port of Werkzeug's `MIMEAccept.best`. |
| `handle_404` | `errors::not_found(path, accept, csp_nonce)` | JSON, or the `not_found.html` page. |
| `handle_405` | `errors::method_not_allowed(path, accept, &allowed)` | JSON with `Allow`, or the Werkzeug page. |
| (Flask's `InternalServerError`) | `errors::internal_server_error()` | The pipeline catches a panic in a handler, logs it and answers with it. |
| (Werkzeug's 308 for `merge_slashes`) | `errors::permanent_redirect(location)` | |
| `shutdown_server()` | `Shared::shutdown_server()`, `Shared::shutdown_requested().await` | Python sends itself SIGINT, or SIGTERM when SIGINT is ignored. Rust wakes the same graceful stop without a signal. `serve` also stops on SIGINT and SIGTERM. |
| `run()`: `request_handler=TlsAwareRequestHandler` | `tls::vet` inside `web::serve` | The rest of `run()` belongs to the slices that own mDNS, leases and the feedback result. |
| `_ensure_task_queue_hooks_for_task_requests` | dropped here | It registers a config callback for `/api/config`. The slice that owns that route ports it. |

### Parts of `web_ui.py` that this slice does not port

| Python | Owner | Notes |
| --- | --- | --- |
| `setup_routes` | `routes::router()` and `pipeline::app` | Each route slice adds its router to `routes::router()`. The pipeline wraps the result. |
| `get_config` | `AppState::config` | The lazy import has no use in Rust. |
| `GITHUB_URL`, `get_project_version`, `_PROJECT_TABLE_RE`, `_PROJECT_NAME_RE`, `_PROJECT_VERSION_RE`, `_version_from_unparsable_pyproject` | dropped, `misc` for `GITHUB_URL` | The binary knows its version at build time: `env!("CARGO_PKG_VERSION")`, as `routes/health.rs` and `mcp::protocol::SERVER_VERSION` do. Python looks in the package metadata and in `pyproject.toml`. The first Rust route that prints the GitHub link adds the constant. |
| `_read_inline_locale_json`, `_compute_file_version`, `_get_module_static_dir`, `_get_template_context`, `_get_minified_file`, `_get_file_version`, `_RTL_LANG_PREFIXES`, the page and static routes inside `setup_routes` | `pages` (`w3-pages`, `w3b-pages-continue`) | `webcore_method_not_allowed_page` waits for these routes. |
| `_task_predefined_options_defaults`, `_task_remaining_time`, `_MISSING_OPTION_DEFAULTS` | `misc` (`w20-misc-routes`) | Helpers of `GET /api/config`. |
| `update_content` | `tasks-write` (`w21-tasks-write`) | |
| `WebFeedbackUI.__init__`, `_ensure_base_config_runtime_hooks_registered`, `_ensure_task_queue_runtime_hooks_registered`, `_CURRENT_WEB_UI_INSTANCE`, `_NETWORK_SECURITY_CALLBACK_REGISTERED`, `_NETWORK_SECURITY_CALLBACK_LOCK`, `_FEEDBACK_TIMEOUT_CALLBACK_REGISTERED`, `_FEEDBACK_TIMEOUT_CALLBACK_LOCK`, `_CONFIG_CHANGED_SSE_CALLBACK_REGISTERED`, `_CONFIG_CHANGED_SSE_CALLBACK_LOCK`, `_LAST_APPLIED_AUTO_RESUBMIT_TIMEOUT` | `service-web` (`w18-service-web`) | This slice replaces one callback. The access list follows the configuration snapshot, so no network-security callback is needed. The timeout and event callbacks stay with the owner. |
| `web_feedback_ui(...)` and the `__main__` block | `service-web` | It builds one `WebFeedbackUI`, runs it and writes `output_file`. `main.rs` builds an `AppState` and calls `web::serve`. The flags that stay are for the owner to choose. |
| `_SWAGGER_ENABLED_TRUTHY_VALUES`, `_is_swagger_enabled_via_env`, `_init_swagger_lazy`, `_register_swagger_disabled_fallback`, `_SWAGGER_DISABLED_FALLBACK_HTML` | none | `GET /apidocs` and `GET /apidocs/` answer a fixed HTML page while Swagger is off, which is the default. No brief names them and no scenario covers them. PLAN.md lists `utoipa` for the live documentation as unproven. Nobody owns these two routes yet. |

## Dropped modules

| Python | Reason |
| --- | --- |
| `web_ui_wsgi.py` (`_web_ui_arguments`, `create_app`, `_LazyApplication` and its `__call__`, `application`, `_app`, `_app_lock`) | The WSGI entry point for Waitress and Gunicorn. The Rust server is one binary with its own listener, so no WSGI server is left to serve. |

## Helpers that Python does not have

| Rust | Purpose |
| --- | --- |
| `pipeline::app(state)`, private `around(state, routes)` | The pipeline around a set of routes. `around` lets a test use routes that the Web UI does not have yet. |
| `environ::RequestView`, `RequestFacts` | The request as Werkzeug sees it, and `g`. |
| `limiter::Policy`, `limiter::limited` | The rate-limit decorators as data. |
| `hosts::NetworkCards`, `SystemCards`, `FixedCards` | The network cards as a trait, so a test fakes them. |
| `state::AppState`, `WebSettings` | The shared state, and the command-line settings that shape the checks. `AppState::new`, `with_parts`, `for_tests`, `for_tests_with_clock`. |
| `settings::load_from_env`, `load`, `parse` | A fail-closed reader of the sections that the checks need. A stand-in until the config slice lands. |
| `routes::get(handler, policy)` | A `GET` route with its policy. |
| `messages::message(key, lang, args)`, `normalize_lang`, `detect_request_lang` | The five server messages of the request layer and the language rules. A local copy until the i18n slice. |
| `pages::render_not_found`, `render_sign_in`, `html_escape`, `ErrorPage` | The two templates and the Werkzeug error pages. |
| `json::flask_json`, `json::object` | The bytes of `jsonify`. |
| `cookie::parse_cookie`, `cookie_value`, `http_date`, `session_cookie_header` | `werkzeug.sansio.http.parse_cookie`, `http_date` and `dump_cookie` for the session cookie. |
| `events::EventBus` | The channel for server-sent events. The SSE slice fills it. |

## How a route plugs in

### The order of the layers

A request goes through these steps. The first one that answers ends it.

1. `RequestView::new` splits the target. A target that `urlsplit` refuses is a 400 page.
2. `get_host` checks `Host` against the trusted hosts and keeps the result.
3. The pipeline probes the router with an `OPTIONS` request that carries `Probe`. A route made with `limited` answers with its policy and its methods. A path with no route answers with the fallback.
4. The default limit counts the request. This happens only when a route matches both the path and the method, and the route has `Policy::Default`. Over the limit: 429 JSON.
5. The access list. Refused: the 403 page, with no nonce.
6. The nonce, `connection_ip` and `visitor_is_hidden` are made. `RequestFacts` exists from here on.
7. The cross-origin write check. Refused: 403 JSON. An untrusted `Host` on a write is a 400 here.
8. The token wall. Refused: 401 or 429, as a sign-in page for a browser page and as JSON otherwise.
9. Routing errors: untrusted `Host` 400, no route 404, merged slashes 308, wrong method 405. Then the automatic `OPTIONS` answer.
10. The route. A named limit counts first, then the extractors read the body, then the handler runs. A panic is a 500 page.

The answer then goes through the after-hooks in reverse order of registration:

1. Security headers: CSP with the nonce, `X-Frame-Options`, `X-Content-Type-Options`, `X-XSS-Protection`, `Referrer-Policy`, `Cross-Origin-Opener-Policy`, `Permissions-Policy`, and the cache policy by path prefix.
2. Rate-limit headers, when a limit counted. `Retry-After` is added on a 429 only when no layer set it.
3. `Vary: Accept-Encoding`.
4. CORS headers.

The after-hooks work on the head of the response. None reads the body, so a stream passes through as it is. The test `a_streamed_answer_gets_the_headers_and_leaves_before_its_body_ends` in `pipeline.rs` proves it with a channel.

### Rate limits

Give each route a policy.

| Policy | Python | Effect |
| --- | --- | --- |
| `Policy::Default` | no decorator | 60 per minute and 10 per second, counted before the access check. |
| `Policy::Exempt` | `@limiter.exempt` | No limit. |
| `Policy::Per("300 per minute")` | `@limiter.limit("300 per minute")` | This limit only, counted inside the route after the checks. The form is `<n> per second`, `minute` or `hour`. |

`limited(route, policy)` wraps a `MethodRouter`. `routes::get(handler, policy)` does it for a `GET`. For another method write `limited(post(handler), policy)`. A text that does not parse panics when the router is built.

### The client, the language and the state

A handler takes what it needs as extractors.

- `State(state): State<AppState>` gives the config, the clock, `state.tasks`, `state.notifier`, `state.events` and the rest.
- `Extension(facts): Extension<RequestFacts>` gives `facts.client_ip` (the visitor, behind a proxy on this computer when there is one), `facts.connection_ip` (who connected), `facts.visitor_is_hidden`, `facts.csp_nonce`, `facts.limiter_key` and `facts.view`.
- `Extension(ClientIp(ip))` gives the client address as an `IpAddr`. The extension is missing when the address does not parse.
- `facts.view` is the `RequestView`: `method`, `path`, `query`, `header("name")`, `cookie("name")`, `query_first("key")` and `content_length()`. `header` takes a lower-case name and returns latin-1 text.
- The language is `messages::detect_request_lang(facts.view.header("accept-language"), &state.config.snapshot().web_ui.language)`. A handler that already takes a `Request` can call `body::request_lang(&req)`.
- A route that must be sure that the caller is on this computer reads `facts.connection_ip` and `facts.visitor_is_hidden`. Copy what the Python route does.

### The body

- `RequiredJsonObject(map)` and `OptionalJsonObject(map)` are the two entry points of Python. Put one in the argument list. They answer the 400 and the 413 themselves. A route that reads a form or a file reads the body itself with `body::read_body`. The multipart rules belong to the uploads slice.
- `body::fields_that_are_not_text`, `body::invalid_value_response` and `body::normalize_line_breaks` are the helpers that the notification routes and `POST /api/submit` call.
- The limits are `MAX_CONTENT_LENGTH`, `MAX_FORM_MEMORY_SIZE` and `MAX_FORM_PARTS`. `request_too_large_response` builds the 413.

### JSON error shapes

Use `errors::json` where Python uses `jsonify`. It writes the same bytes: sorted keys, no spaces, ASCII escapes and a line feed at the end. `axum::Json` does not. Use `errors::json_text` for a text that Python made with `json.dumps`.

| Case | Status | Body | Where |
| --- | --- | --- | --- |
| Over the default or a named limit | 429 | `{"error": "rate_limit_exceeded"}` | `limiter::too_many_requests` |
| Wall: `token_required`, `invalid_token`, `token_not_configured` | 401 | `{"success": false, "error": <code>, "message": <text>}` | `guard::refuse` |
| Wall: `too_many_attempts` | 429 | the same shape, with `Retry-After` | `guard::refuse` |
| Cross-origin write | 403 | `{"success": false, "error": "cross_origin_write_blocked", "message": ...}` in this key order with `, ` and `: ` | `guard::reject_cross_origin_writes` |
| No route, below `/api/` or for a JSON client | 404 | `{"success": false, "error": "not_found"}` | `errors::not_found` |
| Wrong method, same rule | 405 | `{"success": false, "error": "method_not_allowed"}` with `Allow` | `errors::method_not_allowed` |
| Body is no JSON, or no object | 400 | `{"status": "error", "error": "invalid_json" or "invalid_body", "message": ...}` | `InvalidRequestBody` |
| A field has the wrong type | 400 | `{"status": "error", "error": "invalid_value", "fields": [...], "message": ...}` | `body::invalid_value_response` |
| Body too large, below `/api/` | 413 | `{"success": false, "status": "error", "error": "payload_too_large", "message": ...}` | `body::request_too_large_response` |
| `AgentError` | by code | `{"success": false, "error": <message>, "code": <code>}` | `errors::AgentError` |
| A handler panics | 500 | the Werkzeug page | `errors::internal_server_error` |

Every refusal that carries a `Retry-After` or `no-store` sets it itself. The pipeline adds the headers of the other layers.

### An example

```rust
use axum::Router;
use axum::extract::{Extension, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::routing::post;
use serde_json::json;

use crate::web::body::RequiredJsonObject;
use crate::web::environ::RequestFacts;
use crate::web::errors;
use crate::web::limiter::{Policy, limited};
use crate::web::state::AppState;

pub fn routes() -> Router<AppState> {
    Router::new().route(
        "/api/example",
        limited(post(example), Policy::Per("30 per minute")),
    )
}

async fn example(
    State(state): State<AppState>,
    Extension(facts): Extension<RequestFacts>,
    RequiredJsonObject(body): RequiredJsonObject,
) -> Response {
    let tasks = state.tasks.get_task_count();
    tracing::debug!(client = %facts.client_ip, "example asked");
    errors::json(
        StatusCode::OK,
        &json!({ "status": "success", "seen": body.len(), "tasks": tasks }),
    )
}
```

Register the module in `routes::router()` with `.merge(example::routes())`. Test it with `AppState::for_tests()`, `web::app(state)` and `tower::ServiceExt::oneshot`. Put a `ConnectInfo<SocketAddr>` in the request extensions to choose the peer. `tests/web_pipeline.rs` has a `Rig` that does this. Then write a scenario in `contract/scenarios/` and record it from Python with `cargo xtask contract record`.

## Quirks

These are Python behaviors that look wrong. The port keeps each one, and a vector or a scenario records it.

- The default limit counts a request before the access list, the cross-origin check and the token wall run. A client that is refused still uses up its 10 per second.
- A request that no route takes is not counted: no path, wrong method, merged slashes, untrusted `Host`. Flask sets `request.endpoint` only for a match.
- The checks run before the routing errors. A client from outside that asks for a missing path gets 401, not 404. A read with an untrusted `Host` gets its 400 at dispatch, after the hooks. A write gets it inside the cross-origin hook.
- A named limit counts inside the route, after the hooks and before the body is read. A request that the hooks refused does not use it up. A body that is no JSON does.
- `OPTIONS` passes the token wall without a token. Flask answers it itself with `200` and `Allow`, and CORS adds its headers.
- `Retry-After` is set on a 429 by the limiter only when the wall did not set it.
- Flask-Compress takes the first `Vary` line, adds `Accept-Encoding`, and replaces all `Vary` lines with that one. Flask-CORS then adds `Vary: Origin` as a line of its own.
- Flask-CORS reads an origin with one of `*\]?$^[]()` as a regular expression. A bracketed IPv6 bind host falls under this rule, and its entry then matches the wrong strings. `Access-Control-Request-Method` is a substring test on the list of methods. A request without `Origin` gets the first literal origin in sorted order.
- A client that the access list refused has no nonce. Its CSP header holds `'nonce-'` with nothing after it.
- The cache policy depends on the path prefix, not on the route. A status of 400 or more gets `no-store` in place of the long lifetime. A path outside the prefixes gets no `Cache-Control` from this layer.
- `GET /api/feedback` counts as a write for the cross-origin check, because it reads and clears state.
- A request from a proxy on this computer that carries proxy headers but no usable `X-Forwarded-For` is not treated as this computer. Python decides this from the headers alone, and warns once.
- The proxy headers count only when the connection comes from a loopback address. The hop count is from the right: a list that is shorter than the setting gives its first entry. `X-Forwarded-Proto` uses the same rule.
- The rate limiter names its client before the access list is loaded. On the first request it uses the default hop count 1, whatever the file says.
- A token in a header is compared as latin-1 bytes. A token typed in the sign-in page is compared as UTF-8.
- The sign-in route reads its body before it looks at the token. A body that is not an object is a 400 even when no token is configured.
- `jsonify` sorts keys. The cross-origin refusal uses `json.dumps` and keeps the order in which the keys are written.
- A 413 below `/api/` is JSON. Elsewhere it is the Werkzeug page. The message names the total limit alone when `Content-Length` is over it, and lists all three limits otherwise.
- A `Content-Length` that is no integer counts as 0. A chunked body has none.
- `Host` loses a trailing `:80` before the check, and the comparison is case-sensitive.
- Ports in host candidates are read with `str.isdigit()`, so a digit from another script counts.
- The access list is read again after each change of the configuration. The trusted hosts and the CORS list are fixed at start.

Differences on purpose:

- Decision D1: `NaN`, `Infinity` and an integer over 64 bits are invalid JSON in Rust. Python accepts them.
- The body is not compressed. Only `Vary: Accept-Encoding` is there. A client that asks for gzip gets the plain body.
- The start-up notice about the token wall and the other log lines are English.
- A limit text that does not parse stops the start in both languages. Python raises where the decorator is applied. Rust panics in `limited`.

## Tests and vectors

The behavior in this map is replayed against vectors that the Python code wrote. Re-record one with `PYTHONPATH=src "$AIIA_ORACLE_PYTHON" tools/golden/vectors/<name>.py`. The output is the same bytes on every run. The recorders live in `tools/golden/vectors/` and the replays in `crates/ai-intervention-agent/tests/`.

| Vector file | Recorder | Replay | What it holds |
| --- | --- | --- | --- |
| `web_accept.json` | `web_accept.py` | `vectors_web_accept.rs` | the best media type of 3118 `Accept` headers |
| `web_access.json.gz` | `web_access.py` | `vectors_web_access.rs` | forwarded-for chains, client address, access lists, `_is_ip_allowed`, `https` and hidden-visitor rules, bind-host rules |
| `web_auth.json.gz` | `web_auth.py` | `vectors_web_auth.rs` | public paths, presented tokens, both comparisons, session cookie, `credentials_match`, `_clean_api_token`, scripts for `SignInFailures` |
| `web_body.json.gz` | `web_body.py` | `vectors_web_body.rs` | `require_json_object` and `optional_json_object` for content types, bodies and languages, the 413 answers, `fields_that_are_not_text`, `normalize_line_breaks`, `invalid_value_response` |
| `web_cookie.json` | `web_cookie.py` | `vectors_web_cookie.rs` | `parse_cookie`, `http_date` and `dump_cookie` for the session cookie |
| `web_cors.json.gz` | `web_cors.py` | `vectors_web_cors.rs` | 6080 answers of Flask-CORS for bind hosts, ports and requests |
| `web_guard.json.gz` | `web_guard.py` | `vectors_web_guard.rs` | `_client_is_on_this_computer` (3792 cases), `_open_stream_guard` (500 runs through token changes), `_remote_clients_need_token` |
| `web_headers.json.gz` | `web_headers.py` | `vectors_web_headers.rs` | the security headers and cache policy, the rate-limit headers, the `Vary` lines |
| `web_hosts.json.gz` | `web_hosts.py` | `vectors_web_hosts.rs` | `str.isdigit`, `urlsplit`, host candidates, mDNS names, `build_trusted_hosts`, `host_is_trusted`, `get_host`, the card rules |
| `web_json.json.gz` | `web_json.py` | `vectors_web_json.rs` | `loads_bounded`, nesting depth, lone surrogates, the bytes of `jsonify` |
| `web_limiter.json.gz` | `web_limiter.py` | `vectors_web_limiter.rs` | scripted runs of `_check_limits` on a moved clock, the ranking of decisions, the 429 answer |
| `web_messages.json` | `web_messages.py` | `vectors_web_messages.rs` | `normalize_lang`, the `Accept-Language` reading, the five messages in three languages |
| `web_net.json.gz` | `web_net.py` | `vectors_web_net.rs` | `ipaddress` rules for addresses, networks, `in` and the canonical entry |
| `web_origin.json.gz` | `web_origin.py` | `vectors_web_origin.rs` | `_may_change_state`, `_origin_parts`, `is_cross_origin_write`, the write allow-list |
| `web_pages.json.gz` | `web_pages.py` | `vectors_web_pages.rs` | the two templates, the Werkzeug error pages, `escape` |

Scenarios run the real Python server and the Rust server through the same requests (`cargo xtask contract verify webcore`). The 56 `webcore_*` scenarios fall into these families:

| Scenarios | What they hold |
| --- | --- |
| `webcore_access_*`, `webcore_proxy_hops_*` | the access list, a disabled list, bad entries and every spelling of `trusted_proxy_hops` |
| `webcore_wall*`, `webcore_sign_in*` | the token wall, long, short and padded tokens, the throttle, the sign-in route and its cookie by scheme and proxy header |
| `webcore_cross_origin*`, `webcore_cors` | the cross-origin write check and the CORS preflight |
| `webcore_hosts*`, `webcore_paths` | trusted hosts, raw `Host` values, targets with odd paths |
| `webcore_headers`, `webcore_not_found`, `webcore_method_not_allowed`, `webcore_options_head` | the after-hooks, the error answers, `HEAD` and `OPTIONS` |
| `webcore_rate_limit*`, `webcore_request_body*` | the default limit with and without hops, the 413 and the body readers |
| `webcore_order_*` | which layer answers when two refuse: the limit before the access list, an unmatched path, a named limit, an oversize body, the routing errors |
| `webcore_tls_hint` | a TLS handshake on the plain port |

Two scenarios are listed in `contract/pending.txt`. `webcore_cross_origin_feedback` needs `GET /api/feedback` of the feedback routes. `webcore_method_not_allowed_page` needs the page and static routes. With stand-in routes both pass in full, so only the routes are missing.

Unit tests cover what a recording cannot. `tests/web_pipeline.rs` runs the pipeline in process, including a change of the configuration between two requests. The `tests` modules in `guard.rs`, `limiter.rs`, `state.rs`, `tls.rs` and `pipeline.rs` hold the rest.
