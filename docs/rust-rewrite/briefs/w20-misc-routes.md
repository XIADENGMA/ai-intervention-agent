# Brief W20: the small routes, the page config and the skills

Slice name: `misc`. Branch: `rust-rewrite-misc`. Read `routes-common.md` too.

## Goal

Port the routes that no other slice owns, and the skills catalog behind `/api/skills`.

## Routes and Python

- From `web_ui.py` (`:649-1146`): `GET /api/config` (`:667-931`, the page's settings: read it line by line, it joins many parts), `POST /api/close` (`:931-953`), `GET /api/health` (`:953-979`), `GET /api/capabilities` (`:979-1015`), `GET /api/time` (`:1015-1037`), `POST /api/update-language` (`:1037-1146`). Webcore may have ported `health` already (`web/routes/health.rs`): check, and complete or reuse. `GET /` and the template context belong to the pages worker.
- `web_ui_routes/skills.py` (114 lines) and `skill_catalog.py` (read all of it: the catalog of skill directories, `normalize_skill_dirs`, `DEFAULT_SKILL_DIRS` which the config worker ported in part, file reading rules, limits, front matter parsing, the JSON shape). Read `api/config.md`.
- `prompt_switching.py` if `/api/config` uses it.
- `web_ui.py:595-660`: `GET /apidocs` and `GET /apidocs/`. While Swagger is off, which is the default, both answer one fixed HTML page (`_SWAGGER_DISABLED_FALLBACK_HTML`). Port that page and the switch (`AI_AGENT_ENABLE_SWAGGER` and its truthy values). The webcore worker found that no brief owned these two routes. Do not build the live Swagger documentation: when the switch is on, answer like the fallback, say so in the API map and in `decisions/misc.tsv` under the label `swagger-live-open`. The lead asks the user about it later.

## Rust modules you own

`crates/ai-intervention-agent/src/web/routes/{config_api,close,capabilities,time,language,skills}.rs` and `crates/ai-intervention-agent/src/skills/` (the catalog). Add `apidocs.rs` for the two documentation routes. Name your router function `misc_router`.

## Details that need care

- `/api/config` mixes values from the config file, the environment, the notification manager and the process. Port each key and keep the key order. Which keys are hidden from non-loopback clients?
- The skills catalog reads the disk: the paths, symlinks, file size limits, encodings (UTF-8 with errors replaced?), sorting order (by what, and is it locale dependent?). Make the walk deterministic and test it on a temp tree that has odd names (Unicode, spaces, hidden files, broken symlinks).
- `update-language` writes the config: comments kept, and the page language cookie or setting, then the effect on the i18n state of the server.
- `close` stops the server: it calls `shutdown_server` in the state.
- Time route: float formatting of the timestamp.

## Tests you must write

Vectors for the catalog on generated trees (a recorder that builds the tree in a temp dir and records the JSON), for front matter parsing, and for the pure parts of `/api/config`. Scenarios (`misc_*`) for each route with config overlays that flip each key group, plus every error.

## Out of scope

Pages, static files, settings routes of `notify-settings`.
