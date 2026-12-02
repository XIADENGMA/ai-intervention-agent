"""What the notify recorders share: the runtime config in the shape of the Rust section, and events.

Importing this module points the baseline at a temp config file, so import it before any module
of `ai_intervention_agent`. Config values are written the way the Rust section holds them: volume
as a percent, and `auto_request_permission` for the Python name `web_permission_auto_request`.
"""

from __future__ import annotations

import copy
import sys
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).parent))

from _util import isolate_config

isolate_config()

from ai_intervention_agent.notification_manager import NotificationConfig  # noqa: E402
from ai_intervention_agent.notification_models import (  # noqa: E402
    NotificationEvent,
    NotificationTrigger,
)

# The names of the Rust section, with the Python name where it differs.
SECTION_FIELDS = [
    "enabled",
    "debug",
    "web_enabled",
    "auto_request_permission",
    "web_icon",
    "web_timeout",
    "system_enabled",
    "macos_native_enabled",
    "sound_enabled",
    "sound_mute",
    "sound_file",
    "sound_volume",
    "mobile_optimized",
    "mobile_vibrate",
    "retry_count",
    "retry_delay",
    "bark_enabled",
    "bark_url",
    "bark_device_key",
    "bark_icon",
    "bark_action",
    "bark_timeout",
    "bark_url_template",
    "bark_level",
    "bark_volume",
    "bark_sound",
    "bark_call",
    "bark_group",
    "bark_is_archive",
    "bark_ttl",
    "bark_subtitle",
    "bark_image",
    "bark_markdown",
    "bark_retract",
]


def python_config(section: dict[str, Any]) -> NotificationConfig:
    """The runtime config for values written as the Rust section holds them."""
    kwargs = dict(section)
    if "auto_request_permission" in kwargs:
        kwargs["web_permission_auto_request"] = kwargs.pop("auto_request_permission")
    if "sound_volume" in kwargs:
        kwargs["sound_volume"] = kwargs["sound_volume"] / 100.0
    return NotificationConfig(**kwargs)


def section_of(config: NotificationConfig) -> dict[str, Any]:
    """Every field of the Rust section, read from a runtime config."""
    out: dict[str, Any] = {}
    for name in SECTION_FIELDS:
        if name == "auto_request_permission":
            out[name] = config.web_permission_auto_request
        elif name == "sound_volume":
            out[name] = round(config.sound_volume * 100)
        else:
            out[name] = getattr(config, name)
    return out


def make_event(fields: dict[str, Any]) -> NotificationEvent:
    """An immediate event with a copy of the metadata, so a send cannot change the case."""
    return NotificationEvent(
        id=fields["id"],
        title=fields["title"],
        message=fields["message"],
        trigger=NotificationTrigger.IMMEDIATE,
        metadata=copy.deepcopy(fields["metadata"]),
        timestamp=fields["timestamp"],
    )
