"""``release.yml`` must pin ``ovsx`` (``npx --yes ovsx@x.y.z``), same pin for publish and verify-pat.

Floating ``ovsx`` broke a release when upstream validation tightened. Pin semver explicitly;
a nearby comment must explain why (pin / drift / toolchain). No ``latest`` selectors.
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
WORKFLOW = ROOT / ".github" / "workflows" / "release.yml"


def _read_workflow() -> str:
    return WORKFLOW.read_text(encoding="utf-8")


class TestOvsxVersionPinned(unittest.TestCase):
    def test_workflow_file_exists(self) -> None:
        self.assertTrue(WORKFLOW.exists(), f"missing {WORKFLOW}")

    def test_no_floating_ovsx_invocation(self) -> None:
        # Forbid bare ``npx --yes ovsx publish`` / ``ovsx verify-pat``.
        # Allow ``ovsx@x.y.z``.  Use a regex that intentionally does NOT
        # match the pinned form so a single grep tells us about drift.
        text = _read_workflow()
        for verb in ("publish", "verify-pat"):
            unpinned_pattern = rf"npx\s+--yes\s+ovsx\s+{re.escape(verb)}"
            self.assertNotRegex(
                text,
                unpinned_pattern,
                f"release.yml has unpinned ``npx --yes ovsx {verb}``; "
                f"pin to ``ovsx@<x.y.z>`` because a floating tag broke v1.6.1. "
                f"Restore the pin or bump the version, but do not unpin.",
            )

    def test_pinned_version_format(self) -> None:
        text = _read_workflow()
        # Find every ``ovsx@<...>`` and check strict semver.
        # ``\b`` anchors so ``ovsx@@`` won't false-match.
        all_pins = re.findall(r"\bovsx@(\S+)\b", text)
        self.assertTrue(
            all_pins,
            "release.yml is missing any ``ovsx@<version>`` pin; "
            "Open VSX publish needs at least one.",
        )
        for pin in all_pins:
            self.assertRegex(
                pin,
                r"^\d+\.\d+\.\d+$",
                f"ovsx pin {pin!r} is not strict semver. "
                f"Do not use floating selectors (``latest`` / ``next`` / etc.); "
                f"they caused the same drift that broke the v1.6.1 release.",
            )

    def test_publish_and_verify_use_same_pin(self) -> None:
        # Defence-in-depth: if there are two ``ovsx@`` occurrences (one
        # for ``verify-pat`` and one for ``publish``), they must agree.
        # Otherwise we risk validating with one binary and shipping
        # with another; that asymmetry hides
        # toolchain bugs.
        text = _read_workflow()
        pins = set(re.findall(r"\bovsx@(\S+)\b", text))
        self.assertLessEqual(
            len(pins),
            1,
            f"release.yml has multiple ovsx pins {sorted(pins)!r}. "
            f"All ovsx@ invocations must use the same version so the "
            f"verify-pat and publish steps run the same binary.",
        )

    def test_pin_explained_by_nearby_comment(self) -> None:
        # Nearby comment should mention pin / drift / toolchain (see test assertion).
        text = _read_workflow()
        idx = text.find("ovsx@")
        self.assertGreater(idx, 0, "no ``ovsx@`` line found")
        window_start = max(0, idx - 1500)
        window = text[window_start:idx]
        self.assertRegex(
            window,
            r"pin|floating|drift|toolchain|deterministic",
            "release.yml ovsx@ pin should have a nearby comment "
            "explaining why it's pinned. Searched "
            "window above the line; expected pin, floating, drift, "
            "toolchain, or deterministic.",
        )


if __name__ == "__main__":
    unittest.main()
