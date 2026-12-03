"""The files of the repository, as `git ls-files` lists them.

Everything else in the tool asks this index which file a name or a path means. A name that
more than one file carries (`code-highlight.js` lives in the Web UI and in the extension)
resolves to all of them.
"""

from __future__ import annotations

import subprocess
from collections import defaultdict
from dataclasses import dataclass
from pathlib import Path

PACKAGE_DIR = "src/ai_intervention_agent"


@dataclass(frozen=True)
class Repo:
    """The tracked files and the lookups the classifier needs."""

    root: Path
    files: tuple[str, ...]
    file_set: frozenset[str]
    by_name: dict[str, tuple[str, ...]]
    product_modules: frozenset[str]

    def under(self, prefix: str) -> list[str]:
        """Tracked files whose path starts with `prefix`."""
        return [name for name in self.files if name.startswith(prefix)]


def load(root: Path) -> Repo:
    """Index the tracked files of the repository at `root`."""
    done = subprocess.run(
        ["git", "ls-files", "-z"], cwd=root, capture_output=True, check=True
    )
    files = tuple(
        sorted(name for name in done.stdout.decode("utf-8").split("\0") if name)
    )
    by_name: dict[str, list[str]] = defaultdict(list)
    for name in files:
        by_name[name.rsplit("/", 1)[-1]].append(name)
    modules = set()
    prefix = PACKAGE_DIR + "/"
    for name in files:
        if name.startswith(prefix) and name.endswith(".py"):
            parts = name[len(prefix) : -3].split("/")
            if parts[-1] == "__init__":
                parts = parts[:-1]
            if parts:
                modules.add(".".join(parts))
    return Repo(
        root=root,
        files=files,
        file_set=frozenset(files),
        by_name={key: tuple(paths) for key, paths in by_name.items()},
        product_modules=frozenset(modules),
    )
