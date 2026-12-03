"""The "Service stopped" card is a state of the page, and the page leaves it when the service is back.

Report: stop the service from the page, leave the tab open, let the agent ask again. The question
shows up in the same tab (the page polls), but once it is answered the tab says "Service stopped"
again, as if the service were still down. The card was written one way (title, hint, check mark,
no buttons, no animation) and nothing put the waiting page back.

The real ``app.js`` and ``multi_task.js`` run in one Node ``vm`` with a small DOM, a fake clock and a
scripted ``fetch``. There is no jsdom in this repo, and the page is stubbed only where the test does
not look (tabs, task details, notifications); everything that decides what the page shows is real.

After the cutover the page scripts that this file tested are gone. The file stays only as a helper module: other test files import its Node runner and test harness. It holds no tests.
"""

from __future__ import annotations

from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
STATIC_JS = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "js"
APP_JS = STATIC_JS / "app.js"
