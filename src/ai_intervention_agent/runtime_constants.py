"""Runtime constants that must be cheap to import."""

from __future__ import annotations

FEEDBACK_TIMEOUT_DEFAULT = 600
"""Default backend maximum wait time in seconds."""

FEEDBACK_TIMEOUT_MIN = 10
"""Minimum backend wait time in seconds."""

FEEDBACK_TIMEOUT_MAX = 7200
"""Maximum backend wait time in seconds."""

AUTO_RESUBMIT_TIMEOUT_DEFAULT = 240
"""Default frontend auto-resubmit countdown in seconds."""

AUTO_RESUBMIT_TIMEOUT_MIN = 10
"""Minimum non-zero frontend auto-resubmit countdown in seconds."""

AUTO_RESUBMIT_TIMEOUT_MAX = 3600
"""Maximum frontend auto-resubmit countdown in seconds."""

BACKEND_BUFFER = 40
"""Backend buffer seconds added beyond the frontend countdown."""

BACKEND_MIN = 260
"""Backend minimum wait time in seconds."""

WEB_UI_LEASE_RENEW_SECONDS = 10.0
"""How often an MCP process renews its lease on the Web UI, in seconds."""

WEB_UI_LEASE_TTL_SECONDS = 30.0
"""How long a lease lasts without a renewal, in seconds.

Three renewals fit into this time. One late renewal does not end the lease."""

WEB_UI_EXIT_GRACE_SECONDS = 10.0
"""How long a Web UI that exits when unused keeps running after its last lease ended."""

WEB_UI_STARTUP_GRACE_SECONDS = 30.0
"""How long a new Web UI that exits when unused waits for its first lease."""
