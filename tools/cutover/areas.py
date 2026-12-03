"""Which part of the port a test belongs to.

The area names follow the slices of the rewrite (`docs/rust-rewrite/briefs/`). The brief of
the inventory names ten areas. Four more cover tests that would not fit: `sse`, `mdns`,
`logging` and `ui` (the page logic that the WASM page replaces).
"""

from __future__ import annotations

from collections import Counter

from classify import Verdict, product_refs
from evidence import match_route
from features import Features
from repo import Repo

AREAS = (
    "config",
    "tasks",
    "sse",
    "notify",
    "mcp",
    "web-core",
    "uploads",
    "system-routes",
    "service",
    "mdns",
    "skills",
    "pages",
    "logging",
    "ui",
    "misc",
)

MODULE_AREA = {
    "bark_options": "notify",
    "bark_retract": "notify",
    "notification_manager": "notify",
    "notification_models": "notify",
    "notification_providers": "notify",
    "web_ui_routes.notification": "notify",
    "web_ui_routes._config_persistence": "notify",
    "config_manager": "config",
    "config_modules": "config",
    "config_utils": "config",
    "dir_settings": "config",
    "exceptions": "config",
    "prompt_switching": "config",
    "runtime_constants": "config",
    "shared_types": "config",
    "enhanced_logging": "logging",
    "file_validator": "uploads",
    "web_ui_routes._upload_helpers": "uploads",
    "i18n": "web-core",
    "protocol": "web-core",
    "text_safety": "web-core",
    "web_ui_auth": "web-core",
    "web_ui_http": "web-core",
    "web_ui_rate_limiter": "web-core",
    "web_ui_routes._request_body": "web-core",
    "web_ui_routes.auth": "web-core",
    "web_ui_security": "web-core",
    "web_ui_validators": "web-core",
    "local_images": "mcp",
    "mcp_tool_call_metrics": "mcp",
    "server": "mcp",
    "server_config": "mcp",
    "server_feedback": "mcp",
    "feedback_types": "tasks",
    "rw_lock": "tasks",
    "state_machine": "tasks",
    "task_constants": "tasks",
    "task_queue": "tasks",
    "task_queue_singleton": "tasks",
    "web_ui_routes._task_answer": "tasks",
    "web_ui_routes.feedback": "tasks",
    "web_ui_routes.task": "tasks",
    "sse_event_schemas": "sse",
    "process_meta": "service",
    "remote_environment": "service",
    "service_manager": "service",
    "web_ui_config_sync": "service",
    "web_ui_lease": "service",
    "web_ui_lease_keeper": "service",
    "web_ui_routes.lease": "service",
    "web_ui_wsgi": "service",
    "web_ui_mdns": "mdns",
    "web_ui_mdns_utils": "mdns",
    "skill_catalog": "skills",
    "web_ui_routes.skills": "skills",
    "web_ui_routes.system": "system-routes",
    "web_ui_routes.static": "pages",
    "web_ui": "misc",
}

_ROUTE_PREFIX_AREA = (
    ("/api/events", "sse"),
    ("/api/system/sse-stats", "sse"),
    ("/api/system/", "system-routes"),
    ("/api/tasks", "tasks"),
    ("/api/submit", "tasks"),
    ("/api/feedback", "tasks"),
    ("/api/loops", "tasks"),
    ("/api/lease", "service"),
    ("/api/skills", "skills"),
    ("/api/test-bark", "notify"),
    ("/api/notify-new-tasks", "notify"),
    ("/api/get-notification-config", "notify"),
    ("/api/update-notification-config", "notify"),
    ("/api/get-feedback-prompts", "notify"),
    ("/api/update-feedback-config", "notify"),
    ("/api/reset-feedback-config", "notify"),
    ("/api/health", "web-core"),
    ("/api/capabilities", "web-core"),
    ("/api/time", "web-core"),
    ("/api/session", "web-core"),
    ("/api/config", "misc"),
    ("/api/close", "misc"),
    ("/api/update", "misc"),
    ("/static", "pages"),
    ("/icons", "pages"),
    ("/sounds", "pages"),
    ("/fonts", "pages"),
    ("/favicon.ico", "pages"),
    ("/manifest.webmanifest", "pages"),
    ("/notification-service-worker.js", "pages"),
    ("/offline.html", "pages"),
    ("/apidocs", "misc"),
)


def module_area(module: str) -> str:
    """The area of a product module, by its longest known prefix."""
    parts = module.split(".")
    while parts:
        area = MODULE_AREA.get(".".join(parts))
        if area:
            return area
        parts.pop()
    return ""


def route_area(path: str) -> str:
    """The area of a route path."""
    if path == "/":
        return "pages"
    for prefix, area in _ROUTE_PREFIX_AREA:
        if path == prefix or path.startswith(prefix):
            return area
    return ""


def template_routes(feats: Features, routes: list[tuple[str, str]]) -> Counter[str]:
    """The routes of the Python app that a test requests, as `METHOD template`."""
    out: Counter[str] = Counter()
    for key, count in feats.routes.items():
        method, _, path = key.partition(" ")
        concrete = path.replace("{}", "x")
        out[match_route(method, concrete, routes)] += count
    return out


def area_of(
    feats: Features, repo: Repo, verdict: Verdict, routes: list[tuple[str, str]]
) -> str:
    """The area of one test file."""
    if verdict.cls in {"frontend-js-logic", "frontend-js-text"}:
        return "ui"
    if verdict.cls not in {"backend-http", "backend-mcp", "backend-logic", "other"}:
        return verdict.cls
    votes: Counter[str] = Counter()
    for route, count in template_routes(feats, routes).items():
        area = route_area(route.partition(" ")[2])
        if area:
            votes[area] += count * 2
    refs = product_refs(feats, repo)
    for module, count in refs.items():
        area = module_area(module)
        if area and not (module == "web_ui" and votes):
            votes[area] += count
    if not votes:
        return "misc"
    return sorted(votes.items(), key=lambda item: (-item[1], item[0]))[0][0]
