"""R1064 — dropping more pictures than fit adds the ones that fit, then says the limit was reached.

Why this exists
---------------
At most ``MAX_IMAGE_COUNT`` (10) pictures go with an answer.  The three ways to add pictures
treated a number above that differently:

* picking in the file dialog and pasting add as many as fit (``handleFileUpload`` hands every file
  to ``addImageToList``, which refuses what does not fit, one by one);
* **dropping refused the whole drop**: ``dropHandler`` added the number of pictures already in the
  strip to the number of files dropped and, above 10, showed "at most 10 images" and added
  *nothing*.  Eight pictures in the strip and five dropped: none of the five came in, although two
  would have fitted; the same for twelve files dropped on an empty strip, where ten fit.

Decision 52A (the person who owns the page): a drop adds what fits first, then says that the limit
was reached.  The drop of more than fits is no longer a special case:

* with room for at least one picture, every file goes through ``handleFileUpload`` like a pick
  does (one summary: "Processed: 2/5 files successful"), and **after** the summary the limit is
  said once ("at most 10 images") if a file was refused *because the strip was full*: a file that
  was refused for its own reason (a PDF, a file too large) is not the limit's doing, so five files
  of which three were PDFs and two fitted say nothing about a limit;
* a strip that is full already says so at once and processes nothing, as before.

The reason of each refusal is the one R1019 keeps by file (``_failureReasonByFile``), so the notice
does not need a state of its own, and a file dropped again after room was made is not marked by
its earlier refusal (``addImageToList`` forgets the old reason first).  The list of a drop is read
at once: the browser empties it when the event is over, and the upload waits between groups.

The panel of the VS Code extension has no drop target for pictures (it takes them from the
picker, the paste and the clipboard), so there is nothing to change there.

Pattern: C (runtime) — the real ``image-upload.js`` and its minified copy in a Node ``vm`` with the
stand-ins of R561/R736/R1019 (a live file list, a compression that can be held) and the listeners
that ``initializeDragAndDrop`` puts on the document.
"""

from __future__ import annotations

import json
import re
import shutil
from pathlib import Path
from typing import Any

import pytest

from tests.test_image_upload_filelist_batch_one_pass_r561 import (
    IMAGE_UPLOAD_JS,
    _image_upload_harness,
    _run_node,
)
from tests.test_image_upload_live_filelist_r736 import (
    _EXPORT_MARKER,
    _EXTRA_EXPORTS,
    _PRELUDE,
)
from tests.test_image_upload_shows_progress_and_failure_reasons_r1019 import (
    _MORE_EXPORTS,
    _MORE_PRELUDE,
)

needs_node = pytest.mark.skipif(
    shutil.which("node") is None, reason="node runtime unavailable"
)

REPO_ROOT = Path(__file__).resolve().parent.parent
MINIFIED_JS = IMAGE_UPLOAD_JS.with_name("image-upload.min.js")

_DROP_EXPORTS = """
          + '\\nglobalThis.__initializeDragAndDrop = initializeDragAndDrop;'"""

_DROP_PRELUDE = """
        // The page listens on the document; the handler needs the two elements it reveals.
        const documentListeners = [];
        sandbox.document.addEventListener = (type, handler) => {
          documentListeners.push({ type, handler });
        };
        const element = () => ({ classList: { add() {}, remove() {} } });
        sandbox.document.getElementById = (id) =>
          id === 'feedback-text' || id === 'drag-overlay' ? element() : null;
        sandbox.__initializeDragAndDrop();

        // How many pictures were handed to the compression: a refused file never gets there.
        let compressed = 0;
        sandbox.__setCompressImage(async () => {
          compressed += 1;
          return { size: 1024 };
        });

        const picture = (name) => ({ name });
        const notAPicture = (name) => ({ name, type: 'application/pdf' });
        const pictures = (prefix, count) =>
          Array.from({ length: count }, (_, index) => picture(`${prefix}-${index}.png`));

        async function settle() {
          await drive(Promise.resolve());
          for (let i = 0; i < 40; i += 1) await Promise.resolve();
        }

        // Pictures that were in the strip before the drop (no status of theirs is kept).
        async function fill(count) {
          await drive(sandbox.__handleFileUpload(makeFiles(pictures('have', count))));
          sandbox.__statusCalls.length = 0;
          compressed = 0;
        }

        // The live list of a drop: the browser empties it once the event is over.
        function liveList(items) {
          const list = { length: items.length };
          items.forEach((item, index) => { list[index] = item; });
          list.clear = function () {
            for (let i = 0; i < this.length; i += 1) delete this[i];
            this.length = 0;
          };
          return list;
        }

        function drop(list) {
          const event = {
            dataTransfer: { types: ['Files'], files: list },
            preventDefault() {},
            stopPropagation() {},
          };
          for (const listener of documentListeners) {
            if (listener.type === 'drop') listener.handler(event);
          }
          list.clear();
        }

        function dropSpecs(specs) {
          const files = makeFiles(specs);
          const items = [];
          for (let i = 0; i < files.length; i += 1) items.push(files[i]);
          drop(liveList(items));
          return items;
        }

        // [kind, key, params] of everything the page said, in order.
        function said() {
          return sandbox.__statusCalls.map((call) => {
            try {
              const parsed = JSON.parse(call.message);
              return [call.kind, parsed.key, parsed.params];
            } catch (error) {
              return [call.kind, call.message, null];
            }
          });
        }

        const names = () => sandbox.__selectedImages().map((image) => image.name);
"""

LIMIT = ["error", "status.maxImages", {"count": 10}]


def _summary(successful: int, total: int) -> list[Any]:
    kind = "success" if successful else "error"
    return [kind, "status.batchComplete", {"successful": successful, "total": total}]


@pytest.fixture(params=["source", "minified"])
def run(request: pytest.FixtureRequest) -> Any:
    """Runs a case against ``image-upload.js`` and against its minified copy."""
    variant = IMAGE_UPLOAD_JS if request.param == "source" else MINIFIED_JS

    def go(case_js: str) -> Any:
        script = _image_upload_harness(
            _PRELUDE + _MORE_PRELUDE + _DROP_PRELUDE + case_js
        )
        assert _EXPORT_MARKER in script, (
            "tests/test_image_upload_filelist_batch_one_pass_r561.py changed its "
            "export lines; update _EXPORT_MARKER in tests/test_image_upload_live_filelist_r736.py"
        )
        script = script.replace(
            _EXPORT_MARKER,
            _EXPORT_MARKER + _EXTRA_EXPORTS + _MORE_EXPORTS + _DROP_EXPORTS,
        )
        assert repr(str(IMAGE_UPLOAD_JS)) in script
        script = script.replace(repr(str(IMAGE_UPLOAD_JS)), repr(str(variant)))
        return json.loads(_run_node(script))

    return go


def _limit_notices(said: list[list[Any]]) -> int:
    return sum(1 for entry in said if entry == LIMIT)


@needs_node
class TestADropAddsWhatFits:
    def test_two_of_five_fit_and_the_limit_is_said_after_the_summary(
        self, run: Any
    ) -> None:
        got = run(
            """
            await fill(8);
            dropSpecs(pictures('drop', 5));
            await settle();
            process.stdout.write(JSON.stringify({ names: names(), said: said(), compressed }));
            """
        )
        assert got["names"] == [f"have-{i}.png" for i in range(8)] + [
            "drop-0.png",
            "drop-1.png",
        ]
        # Probe validity: the three files that did not fit never reached the compression.
        assert got["compressed"] == 2
        assert got["said"][-2:] == [_summary(2, 5), LIMIT]

    def test_twelve_dropped_on_an_empty_strip_fill_it_to_ten(self, run: Any) -> None:
        got = run(
            """
            dropSpecs(pictures('drop', 12));
            await settle();
            process.stdout.write(JSON.stringify({ names: names(), said: said() }));
            """
        )
        assert got["names"] == [f"drop-{i}.png" for i in range(10)]
        assert got["said"][-2:] == [_summary(10, 12), LIMIT]

    def test_one_picture_too_many_adds_the_one_that_fits(self, run: Any) -> None:
        got = run(
            """
            await fill(9);
            dropSpecs(pictures('drop', 2));
            await settle();
            process.stdout.write(JSON.stringify({ names: names(), said: said() }));
            """
        )
        assert got["names"][-1] == "drop-0.png"
        assert len(got["names"]) == 10
        assert got["said"][-2:] == [_summary(1, 2), LIMIT]

    def test_the_list_of_the_drop_is_read_before_the_browser_empties_it(
        self, run: Any
    ) -> None:
        # ``drop`` empties the live list as soon as the handlers return, like a real drop; the
        # upload waits for the pause between two groups of three, long after that.
        got = run(
            """
            await fill(6);
            dropSpecs(pictures('drop', 7));
            await settle();
            process.stdout.write(JSON.stringify({ names: names(), said: said() }));
            """
        )
        assert [name for name in got["names"] if name.startswith("drop")] == [
            f"drop-{i}.png" for i in range(4)
        ]
        assert got["said"][-2:] == [_summary(4, 7), LIMIT]

    def test_files_refused_for_their_own_reason_do_not_say_the_strip_is_full(
        self, run: Any
    ) -> None:
        got = run(
            """
            await fill(8);
            dropSpecs([
              notAPicture('a.pdf'), notAPicture('b.pdf'), notAPicture('c.pdf'), picture('p.png'),
            ]);
            await settle();
            process.stdout.write(JSON.stringify({ names: names(), said: said() }));
            """
        )
        assert got["names"][-1] == "p.png"
        assert len(got["names"]) == 9
        assert got["said"][-1] == _summary(1, 4)
        assert _limit_notices(got["said"]) == 0

    def test_a_refused_file_among_the_dropped_does_not_use_up_the_room(
        self, run: Any
    ) -> None:
        got = run(
            """
            await fill(8);
            dropSpecs([
              notAPicture('a.pdf'), picture('p0.png'), picture('p1.png'), picture('p2.png'),
            ]);
            await settle();
            process.stdout.write(JSON.stringify({ names: names(), said: said() }));
            """
        )
        assert got["names"][-2:] == ["p0.png", "p1.png"]
        assert len(got["names"]) == 10
        assert got["said"][-2:] == [_summary(2, 4), LIMIT]

    def test_control_a_drop_that_fits_exactly_says_nothing_about_a_limit(
        self, run: Any
    ) -> None:
        got = run(
            """
            await fill(8);
            dropSpecs(pictures('drop', 2));
            await settle();
            process.stdout.write(JSON.stringify({ names: names(), said: said() }));
            """
        )
        assert len(got["names"]) == 10
        assert got["said"][-1] == _summary(2, 2)
        assert _limit_notices(got["said"]) == 0

    def test_control_a_drop_without_files_does_nothing(self, run: Any) -> None:
        got = run(
            """
            await fill(3);
            drop(liveList([]));
            await settle();
            process.stdout.write(JSON.stringify({ names: names(), said: said() }));
            """
        )
        assert len(got["names"]) == 3
        assert got["said"] == []


@needs_node
class TestAFullStripSaysSoAtOnce:
    def test_nothing_is_processed_and_the_limit_is_said_once(self, run: Any) -> None:
        got = run(
            """
            await fill(10);
            dropSpecs(pictures('drop', 3));
            await settle();
            process.stdout.write(JSON.stringify({ names: names(), said: said(), compressed }));
            """
        )
        assert len(got["names"]) == 10
        assert got["compressed"] == 0
        assert got["said"] == [LIMIT]

    def test_a_single_file_on_a_full_strip_says_the_same(self, run: Any) -> None:
        got = run(
            """
            await fill(10);
            dropSpecs(pictures('drop', 1));
            await settle();
            process.stdout.write(JSON.stringify({ said: said(), compressed }));
            """
        )
        assert got["compressed"] == 0
        assert got["said"] == [LIMIT]


@needs_node
class TestTheNoticeBelongsToItsOwnDrop:
    def test_a_second_drop_while_the_first_is_processed_cannot_mix_them_up(
        self, run: Any
    ) -> None:
        got = run(
            """
            await fill(8);
            const compression = holdCompression();
            dropSpecs(pictures('first', 5));
            await settle();
            // Two placeholders are in the strip (it is full) and the compression waits.
            const full = sandbox.__selectedImages().length;
            sandbox.__statusCalls.length = 0;
            dropSpecs(pictures('second', 1));
            const saidAtOnce = said();
            compression.releaseAll();
            await settle();
            process.stdout.write(JSON.stringify({ full, saidAtOnce, names: names(), said: said() }));
            """
        )
        assert got["full"] == 10
        assert got["saidAtOnce"] == [LIMIT]
        assert "second-0.png" not in got["names"]
        assert got["names"][-2:] == ["first-0.png", "first-1.png"]
        assert got["said"][-2:] == [_summary(2, 5), LIMIT]

    def test_a_file_refused_once_is_not_held_against_a_later_drop(
        self, run: Any
    ) -> None:
        got = run(
            """
            await fill(8);
            const dropped = dropSpecs(pictures('drop', 5));
            await settle();
            // Room for three again: the three files that were refused for the limit come back.
            const taken = names();
            sandbox.__selectedImages().splice(0, 3);
            sandbox.__statusCalls.length = 0;
            drop(liveList(dropped.slice(2)));
            await settle();
            process.stdout.write(JSON.stringify({ taken, names: names(), said: said() }));
            """
        )
        assert got["taken"][-2:] == ["drop-0.png", "drop-1.png"]
        assert got["names"][-3:] == ["drop-2.png", "drop-3.png", "drop-4.png"]
        assert got["said"][-1] == _summary(3, 3)
        assert _limit_notices(got["said"]) == 0


class TestTheOldWholeDropRefusalIsGone:
    def test_the_drop_handler_no_longer_adds_up_the_files_and_the_strip(self) -> None:
        source = IMAGE_UPLOAD_JS.read_text(encoding="utf-8")
        start = source.index("const dropHandler = function")
        body = source[start : source.index('addDocumentListener("dragenter"', start)]
        assert "selectedImages.length + files.length" not in body
        assert "totalFiles" not in body
        assert re.search(r"handleFileUpload\(", body)

    def test_the_minified_copy_is_the_source(self) -> None:
        # The page loads the minified copy; the harness above runs both, this pins that the copy
        # holds the new handler too (a stale copy would run the old one in production).
        minified = MINIFIED_JS.read_text(encoding="utf-8")
        assert "totalFiles" not in minified
