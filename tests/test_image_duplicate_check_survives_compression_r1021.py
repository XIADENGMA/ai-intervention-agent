"""R1021 — a picture that was shrunk is still recognised when it is picked again.

``addImageToList`` refuses a file that is already in the strip: same name, same size, same
``lastModified``.  But the item in the list is not left as it was picked: when the picture has
been read and shrunk (every large photo is), its ``size`` is replaced by the size of the shrunk
picture, which is what the thumbnail shows and what will be sent.  The comparison then looked at
that size and at the size of the file that was picked *now*, so two things went wrong:

* a picture picked again after it had been shrunk was not seen to be the same file and was added a
  second time: on the real page in Chromium a 9,017,503-byte ``photo-4032.jpg`` picked twice
  gave two items of 226,968 bytes (picked again *while* it was still being shrunk, the placeholder
  still carried the original size and the second one was refused, so how often it worked depended
  on how long the picture took);
* a different file whose size happens to be the size an earlier picture was shrunk to, with the
  same name and date, was refused as a duplicate.

The item now also remembers ``originalSize``, the size of the file as it was picked, and the
check compares that one.  An item without it (nothing in the page makes one, but a copy of the
list may come from older state) falls back to ``size``.  What the thumbnail shows, ``size``, is
unchanged.

Pattern: C (runtime) — the real ``image-upload.js`` in a Node ``vm`` with a compression stand-in
that gives back a picture of a chosen size, like the harness of R1019.
"""

from __future__ import annotations

import json
import shutil
from typing import Any

import pytest

from tests.test_image_upload_filelist_batch_one_pass_r561 import (
    _image_upload_harness,
    _run_node,
)
from tests.test_image_upload_live_filelist_r736 import (
    _EXPORT_MARKER,
    _EXTRA_EXPORTS,
    _PRELUDE,
)

needs_node = pytest.mark.skipif(
    shutil.which("node") is None, reason="node runtime unavailable"
)

_MORE_EXPORTS = """
          + '\\nglobalThis.__selectedImages = function () { return selectedImages; };'
          + '\\nglobalThis.__clearAllImages = function () { clearAllImages(); };'"""

_MORE_PRELUDE = """
        // A picked file; the same name, size and date make it "the same file picked again".
        function aFile(spec) {
          return {
            name: spec.name,
            type: spec.type || 'image/png',
            size: spec.size === undefined ? 2048 : spec.size,
            lastModified: spec.lastModified === undefined ? 1 : spec.lastModified,
          };
        }

        // What the file chooser hands over: a live list of the files picked together.
        function pick(...specs) {
          const list = { length: specs.length };
          specs.forEach((spec, index) => { list[index] = aFile(spec); });
          return list;
        }

        async function upload(...specs) {
          await drive(sandbox.__handleFileUpload(pick(...specs)));
        }

        // Every picture is shrunk to ``size`` bytes.
        function shrinkTo(size) {
          sandbox.__setCompressImage(async () => ({ size }));
        }

        async function flush() {
          for (let i = 0; i < 30; i += 1) await Promise.resolve();
        }

        // A compression that never finishes by itself: calls wait until ``releaseAll``.
        function holdCompression(size) {
          const waiting = [];
          sandbox.__setCompressImage(() => new Promise((resolve) => waiting.push(resolve)));
          return {
            waiting: () => waiting.length,
            releaseAll() { waiting.splice(0).forEach((resolve) => resolve({ size })); },
          };
        }

        function inTheList() {
          return sandbox.__selectedImages().map((image) => `${image.name}:${image.size}`);
        }

        // How many times the page said that a file was already there.
        function duplicateReports() {
          return sandbox.__statusCalls.filter(
            (call) => call.kind === 'error'
              && call.message === '{"key":"status.imageDuplicate","params":null}',
          ).length;
        }
"""


def _run(case_js: str) -> Any:
    script = _image_upload_harness(_PRELUDE + _MORE_PRELUDE + case_js)
    assert _EXPORT_MARKER in script, (
        "tests/test_image_upload_filelist_batch_one_pass_r561.py changed its "
        "export lines; update _EXPORT_MARKER in tests/test_image_upload_live_filelist_r736.py"
    )
    script = script.replace(
        _EXPORT_MARKER, _EXPORT_MARKER + _EXTRA_EXPORTS + _MORE_EXPORTS
    )
    return json.loads(_run_node(script))


@needs_node
class TestAShrunkPictureIsStillRecognised:
    def test_a_picture_picked_again_after_it_was_shrunk_is_a_duplicate(self) -> None:
        got = _run(
            """
            shrinkTo(1024);
            await upload({ name: 'photo.png' });
            const first = inTheList();
            await upload({ name: 'photo.png' });
            const second = inTheList();
            await upload({ name: 'photo.png' });
            process.stdout.write(JSON.stringify({
              first, second, third: inTheList(), duplicates: duplicateReports(),
            }));
            """
        )
        assert got["first"] == ["photo.png:1024"]  # probe: it was shrunk
        assert got["second"] == ["photo.png:1024"]
        assert got["third"] == ["photo.png:1024"]
        assert got["duplicates"] == 2

    def test_a_picture_picked_again_with_other_pictures_in_the_list(self) -> None:
        got = _run(
            """
            shrinkTo(512);
            await upload({ name: 'a.png', lastModified: 1 }, { name: 'b.png', lastModified: 2 });
            await upload({ name: 'b.png', lastModified: 2 }, { name: 'c.png', lastModified: 3 });
            process.stdout.write(JSON.stringify({
              list: inTheList(), duplicates: duplicateReports(),
            }));
            """
        )
        assert got["list"] == ["a.png:512", "b.png:512", "c.png:512"]
        assert got["duplicates"] == 1

    def test_a_different_file_of_the_size_the_first_was_shrunk_to_is_added(
        self,
    ) -> None:
        got = _run(
            """
            shrinkTo(1024);
            await upload({ name: 'photo.png', size: 2048 });
            shrinkTo(512);
            // Same name and date, and a size that equals what the first picture was shrunk to.
            await upload({ name: 'photo.png', size: 1024 });
            process.stdout.write(JSON.stringify({
              list: inTheList(), duplicates: duplicateReports(),
            }));
            """
        )
        assert got["list"] == ["photo.png:1024", "photo.png:512"]
        assert got["duplicates"] == 0


@needs_node
class TestWhatDidNotChange:
    def test_control_a_picture_removed_from_the_list_can_be_picked_again(self) -> None:
        got = _run(
            """
            shrinkTo(1024);
            await upload({ name: 'photo.png' });
            sandbox.__clearAllImages();
            const cleared = inTheList();
            await upload({ name: 'photo.png' });
            process.stdout.write(JSON.stringify({
              cleared, list: inTheList(), duplicates: duplicateReports(),
            }));
            """
        )
        assert got["cleared"] == []
        assert got["list"] == ["photo.png:1024"]
        assert got["duplicates"] == 0

    def test_control_the_same_file_twice_in_one_pick_is_added_once(self) -> None:
        got = _run(
            """
            shrinkTo(1024);
            await upload({ name: 'photo.png' }, { name: 'photo.png' });
            process.stdout.write(JSON.stringify({
              list: inTheList(), duplicates: duplicateReports(),
            }));
            """
        )
        assert got["list"] == ["photo.png:1024"]
        assert got["duplicates"] == 1

    def test_control_picked_again_while_it_is_still_being_shrunk(self) -> None:
        got = _run(
            """
            const compression = holdCompression(1024);
            const first = sandbox.__handleFileUpload(pick({ name: 'photo.png' }));
            await flush();
            await drive(sandbox.__handleFileUpload(pick({ name: 'photo.png' })));
            const meanwhile = {
              list: inTheList(),
              duplicates: duplicateReports(),
              started: compression.waiting(),
            };
            compression.releaseAll();
            await drive(first);
            process.stdout.write(JSON.stringify({ meanwhile, after: inTheList() }));
            """
        )
        assert got["meanwhile"] == {
            "list": ["photo.png:2048"],
            "duplicates": 1,
            "started": 1,
        }
        assert got["after"] == ["photo.png:1024"]

    def test_control_a_picture_that_needed_no_shrinking_is_recognised(self) -> None:
        got = _run(
            """
            shrinkTo(2048);
            await upload({ name: 'small.png' });
            await upload({ name: 'small.png' });
            process.stdout.write(JSON.stringify({
              list: inTheList(), duplicates: duplicateReports(),
            }));
            """
        )
        assert got == {"list": ["small.png:2048"], "duplicates": 1}

    @pytest.mark.parametrize(
        "other",
        [
            {"name": "photo.png", "lastModified": 2},
            {"name": "photo.png", "size": 4096},
            {"name": "other.png"},
        ],
        ids=["other date", "other size", "other name"],
    )
    def test_control_a_file_that_differs_is_added(self, other: dict[str, Any]) -> None:
        got = _run(
            f"""
            shrinkTo(1024);
            await upload({{ name: 'photo.png' }});
            await upload({json.dumps(other)});
            process.stdout.write(JSON.stringify({{
              count: inTheList().length, duplicates: duplicateReports(),
            }}));
            """
        )
        assert got == {"count": 2, "duplicates": 0}

    def test_control_the_list_shows_the_size_that_will_be_sent(self) -> None:
        got = _run(
            """
            shrinkTo(1024);
            await upload({ name: 'photo.png', size: 2048 });
            const image = sandbox.__selectedImages()[0];
            process.stdout.write(JSON.stringify({ size: image.size }));
            """
        )
        assert got == {"size": 1024}

    def test_an_item_that_has_no_original_size_is_compared_by_its_size(self) -> None:
        got = _run(
            """
            shrinkTo(1024);
            // What an item looked like before it remembered the size of the file picked.
            sandbox.__selectedImages().push({
              id: 1, name: 'old.png', size: 2048, base64: 'x', lastModified: 1,
            });
            await upload({ name: 'old.png', size: 2048 });
            process.stdout.write(JSON.stringify({
              count: inTheList().length, duplicates: duplicateReports(),
            }));
            """
        )
        assert got == {"count": 1, "duplicates": 1}
