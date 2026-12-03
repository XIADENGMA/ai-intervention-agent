"""Record vectors for file names with dots, from `tests/test_filename_with_dots_is_not_a_path_r880.py`.

A name with `..` inside it is no path: only `/` and `\\` leave a folder. Four places read a name
and must say the same: the validator (`file_validator.py`), the upload helper
(`_upload_helpers.py`), the page script (`validation-utils.js`, in two files, one minified) and
the submit route. This recorder asks the first three about the 22 names of the test and about a
generated set of names, and the page script through `node`, as the test does.

Sets:

- `names`: for each name, in this order:
  - `validator`: `validate_uploaded_file(PNG, name)` as `[valid, errors, warnings]`.
  - `helper`: the names that `extract_uploaded_images` returns for one file called `name`. A
    mock request hands the name over untouched, so a backslash reaches the helper. Werkzeug
    would read it as an escape and drop it.
  - `page`: `validateFilename(name)` and `validateImageFile({name, type: 'image/png', size: 5000})`
    of the page script. The translator of the page hands back the key of a message, so an error
    is a key. The recorder checks that the plain file and the minified one agree.
- `literal`: the 22 names of the test in three groups, `dots_inside`, `only_dots` and
  `separators`, as the test names them. Their answers are in `names`.
- `texts`: the messages that the test compares.

The route half of the test is in the scenario `images_filename_dots`.

Every input is the same on every run: the generated names come from a fixed alphabet in order.
"""

from __future__ import annotations

import itertools
import json
import logging
import shutil
import subprocess
import sys
from pathlib import Path
from typing import Any
from unittest.mock import MagicMock

sys.path.insert(0, str(Path(__file__).parent))

from _uploads_blob import Blob
from _util import REPO, isolate_config, write_vectors

isolate_config()
logging.disable(logging.CRITICAL)

from ai_intervention_agent.file_validator import FileValidator  # noqa: E402
from ai_intervention_agent.web_ui_routes._upload_helpers import (  # noqa: E402
    extract_uploaded_images,
)

JS_DIR = REPO / "src" / "ai_intervention_agent" / "static" / "js"
PAGE_SCRIPTS = [JS_DIR / "validation-utils.js", JS_DIR / "validation-utils.min.js"]

PNG = b"\x89PNG\r\n\x1a\n" + b"\x00" * 200

# The names of the test, with its groups.
DOTS_INSIDE = [
    "a..b.png",
    "report..final.png",
    "v1..2.png",
    "photo..png",
    "a...b.png",
    "wait....png",
    "..png",
    "x..",
]
ONLY_DOTS_NAMES = [".", "..", "...", "....", " .. ", ".. "]
SEPARATORS = [
    "../a.png",
    "a/../b.png",
    "..\\a.png",
    "a\\..\\b.png",
    "a/b.png",
    "a\\b.png",
    "/a.png",
    "\\a.png",
]
LITERAL = DOTS_INSIDE + ONLY_DOTS_NAMES + SEPARATORS

# Names around the rule. A name is built from these pieces, up to four of them. The pieces hold the
# dots, the separators, a name that is a letter, spaces of three kinds, and NUL.
PIECES = ["a", ".", "/", "\\", " ", "\x00", "\u3000"]
EXTRA = [
    "a..b\x00.png",
    "...png",
    "x.png.",
    "a. .b.png",
    " ..a.png",
    "a.. .png",
    "\u00a0..\u00a0",
    "\x85..",
    "..\x1f",
    "a..b.exe",
    "a..b.PNG",
    "..\\..\\etc\\passwd",
    "../../../etc/passwd",
    "C:\\a..b.png",
    "a" * 251 + ".png",
    "a" * 252 + ".png",
]

NODE_SCRIPT = """
const fs = require('fs');
const vm = require('vm');
const code = fs.readFileSync(__SOURCE__, 'utf8')
  + '\\nglobalThis.__ValidationUtils = ValidationUtils;';
const sandbox = {};
vm.createContext(sandbox);
vm.runInContext(code, sandbox);
const utils = sandbox.__ValidationUtils;
const answer = { filename: {}, image: {} };
for (const name of __NAMES__) {
  answer.filename[name] = utils.validateFilename(name);
  answer.image[name] = utils.validateImageFile({ name, type: 'image/png', size: 5000 });
}
process.stdout.write(JSON.stringify(answer));
"""


def generated_names() -> list[str]:
    names: list[str] = []
    seen: set[str] = set(LITERAL) | set(EXTRA)
    for length in range(1, 5):
        for combo in itertools.product(PIECES, repeat=length):
            name = "".join(combo)
            if name not in seen:
                seen.add(name)
                names.append(name)
    return names


def all_names() -> list[str]:
    return [*LITERAL, *EXTRA, *generated_names()]


def page_answers(source: Path, names: list[str]) -> dict[str, dict[str, Any]]:
    node = shutil.which("node")
    assert node is not None, "node runtime is needed to record the page script"
    script = NODE_SCRIPT.replace("__SOURCE__", json.dumps(str(source))).replace(
        "__NAMES__", json.dumps(names)
    )
    proc = subprocess.run(
        [node, "-e", script],
        check=False,
        capture_output=True,
        text=True,
        timeout=120,
    )
    assert proc.returncode == 0, f"node: {proc.stderr!r}"
    return json.loads(proc.stdout)


def verdict(name: str) -> list[Any]:
    result = FileValidator().validate_file(PNG, name)
    return [result["valid"], result["errors"], result["warnings"]]


def kept(name: str) -> list[str]:
    upload = MagicMock()
    upload.filename = name
    upload.content_type = "image/png"
    upload.read.return_value = PNG
    request = MagicMock()
    request.files = {"image_0": upload}
    return [image["filename"] for image in extract_uploaded_images(request)]


def main() -> None:
    names = all_names()
    plain, minified = (page_answers(source, names) for source in PAGE_SCRIPTS)
    # The test runs every rule on both files. A name on which they differ would need two answers.
    for kind in ("filename", "image"):
        for name in names:
            assert plain[kind][name] == minified[kind][name], (kind, name)

    rows = []
    for name in names:
        rows.append(
            {
                "name": name,
                "validator": verdict(name),
                "helper": kept(name),
                "page": {
                    "filename": plain["filename"][name],
                    "image": plain["image"][name],
                },
            }
        )
    data = {
        "recorded_by": "tools/golden/vectors/images_filenames.py",
        "from_tests": "tests/test_filename_with_dots_is_not_a_path_r880.py",
        "png": Blob(PNG).spec(),
        "texts": {
            "illegal_character": "文件名包含非法字符",
            "only_dots": "文件名无效（空或只包含点）",
            "page_traversal": "validation.filenamePathTraversal",
        },
        "literal": {
            "dots_inside": DOTS_INSIDE,
            "only_dots": ONLY_DOTS_NAMES,
            "separators": SEPARATORS,
        },
        "names": rows,
    }
    path = write_vectors("images_filenames", data)
    print(f"wrote {path}: {len(rows)} names", file=sys.stderr)


if __name__ == "__main__":
    main()
