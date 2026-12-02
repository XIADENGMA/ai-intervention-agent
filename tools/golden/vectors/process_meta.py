"""Record vectors for `process_meta.py`: the project-name rule of `is_this_project`."""

from __future__ import annotations

import random
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))

from _util import case_mix, isolate_config, tricky_strings, write_vectors

isolate_config()

from ai_intervention_agent import process_meta as p  # noqa: E402

NAME = "ai-intervention-agent"

NAMES: list = [
    NAME,
    "ai_intervention_agent",
    "ai.intervention.agent",
    "AI-Intervention-Agent",
    "Ai_Intervention.Agent",
    "ai--intervention__agent",
    "ai-_.intervention-_.agent",
    "ai-intervention-agent-extra",
    "ai-intervention",
    "agent",
    "ai intervention agent",
    "aiinterventionagent",
    "-ai-intervention-agent",
    "ai-intervention-agent-",
    "_ai-intervention-agent_",
    "ai-intervention-agent\n",
    " ai-intervention-agent",
    "ai-intervention-agent\x00",
    "ai\u2010intervention\u2010agent",
    "ai\u2212intervention\u2212agent",
    "\u0130-intervention-agent",
    "ai-intervent\u0131on-agent",
    "ai-\u212aintervention-agent",
    "AI-INTERVENTION-AGENT",
    "",
    "-",
    "_",
    ".",
    "a",
    "x" * 300,
    # Not strings: the answer is always false.
    None,
    True,
    False,
    0,
    1,
    1.5,
    [],
    [NAME],
    {},
    {"name": NAME},
]
NAMES += tricky_strings(3, 300)

rng = random.Random(21)
for _ in range(600):
    parts = [case_mix(rng, word) for word in ("ai", "intervention", "agent")]
    seps = [
        "".join(rng.choice("-_.") for _ in range(rng.randint(1, 4))) for _ in range(2)
    ]
    text = parts[0] + seps[0] + parts[1] + seps[1] + parts[2]
    roll = rng.random()
    if roll < 0.2:
        i = rng.randrange(len(text))
        text = text[:i] + text[i + 1 :]
    elif roll < 0.35:
        i = rng.randrange(len(text) + 1)
        text = text[:i] + rng.choice(["x", " ", "-", "\u0301", "\u017f"]) + text[i:]
    elif roll < 0.45:
        text = rng.choice([" ", "\t", "\n"]) + text
    NAMES.append(text)

data = {"is_this_project": [{"in": n, "out": p.is_this_project(n)} for n in NAMES]}
write_vectors("process_meta", data)
