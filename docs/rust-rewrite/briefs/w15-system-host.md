# Brief W15: system routes, host actions and the API token

Slice name: `system-host`. Branch: `rust-rewrite-system-host`. Read `routes-common.md` too.

## Goal

Port the routes that act on the host or on the token: open the config file in an editor, tell the page whether the network base URL is usable, remember that the iOS hint was dismissed, and show or rotate the API token.

## Routes and Python

`web_ui_routes/system.py` (read the whole file once; the other half goes to the `system-obs` worker):

- Helpers `:174-230`, `:590-640` (`_compute_age_seconds_from_iso`, `_safe_token_age_seconds` is shared with `system-obs`: if their branch has `web/system_common.rs`, use it; else write your own in `web/system_host.rs` and let the lead unify) and `:1384-1540` (client IP, loopback test, API token extraction and authorization, `_resolve_allowed_paths`, `_detect_default_editor`, `_system_open_command`).
- `POST /api/system/open-config-file` (`:1551-1818`) and `GET /api/system/open-config-file/info` (`:3046-3121`).
- `GET /api/system/network-base-url-status` (`:1818-1942`).
- `POST /api/system/ios-a2hs-dismiss` (`:1942-2008`).
- `POST /api/system/rotate-api-token` (`:2646-2795`) and `GET /api/system/api-token-info` (`:2795-2939`).
- `web_ui_routes/_config_persistence.py` (36 lines) if these routes use it.
- Read `api/config.md` (the config slice) for the typed access and the write path (token rotation writes the config file and keeps comments), `api/mdns.md` for network facts, and `remote_environment.py` if it is used.

## Rust modules you own

`crates/ai-intervention-agent/src/web/routes/system/{open_config,network_url,ios_a2hs,token}.rs`, `web/system_host.rs` (editor detection, open command, allowed paths). Name your router function `host_router`. The `system-obs` worker edits `routes/system/mod.rs` as well: keep your lines to the module list and the router function.

## Details that need care

- The editor launch spawns a process. Do not run a real editor in tests: put the spawn behind a trait with a fake. Check which commands Python builds on macOS, Linux and Windows, and which environment variables and PATH lookups it uses. Port the command building as pure functions with vectors.
- Allowed paths and symlinks: port the checks as they are, including what `Path.resolve()` does with a missing file.
- Token rotation: random token format (length, alphabet), file write with comments kept, the `rotated_at` stamp, what the page sees afterwards, and the effect on the wall (the state must read the new token without a restart: find how Python does it and do the same through `ConfigHandle`).
- iOS dismiss: where it is stored (config or a file) and the format.

## Tests you must write

Vectors for the pure helpers (editor detection with a fake PATH, open command per platform name, allowed paths with a temp tree, token age, the token generator's shape). Scenarios (`system_host_*`) for each route and error with an isolated config file. A scenario for rotation must read the config file afterwards (use a step that fetches `/api/system/api-token-info`).

## Out of scope

The routes of `system-obs`, a real editor launch.
