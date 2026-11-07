"""R1029: the preview of a picture that is still in the composer is not revoked as "expired".

Every picture the reviewer attaches gets a blob URL (``createObjectURL`` of the shrunk file) that the
strip of thumbnails and the large view load as ``previewUrl``. The page keeps a list of the blob URLs
it made and revokes each one that is older than ``OBJECT_URL_MAX_AGE_MS`` (20 minutes), once every
5 minutes and whenever the page becomes visible again. That is a net for URLs that nobody revoked, but
it does not ask whether anybody still uses the URL, and the preview of a picture is used for as long
as the picture is attached:

* the thumbnail that is on screen keeps its pixels, but the next time it is drawn (switching to
  another task and back draws the whole strip again) it has a dead address and shows a broken image;
* the large view of the picture (a click on its thumbnail) has nothing to load;
* the picture itself is still attached and will be sent with the answer (the file is what goes out,
  not the URL), and picking the same file again is refused as a duplicate, so the reviewer sees a
  broken thumbnail they cannot replace without removing it first.

Revoking frees nothing while the item holds its file (the blob lives as long as the ``File``), so the
net now leaves alone every URL that is the ``previewUrl`` of a picture in the composer or parked for
another task (``taskImages``), and still reclaims what nobody uses: the pictures of a task that closed,
or of a composer that was emptied without revoking.

These tests run the real ``image-upload.js`` in Node, through the harness of the object-URL tests.
"""

from __future__ import annotations

import json
import unittest
from typing import Any

from tests.test_image_upload_object_url_lifecycle_r452 import (
    _image_upload_harness,
    _node_available,
    _read_source,
    _run_node,
)

_HELPERS = """
        const inContext = (code) => vm.runInContext(code, sandbox);
        const pictureOf = (id, url) => ({ id, name: 'p' + id + '.png', previewUrl: url });
        const later = () => sandbox.__setNow(1700000000000 + exported.OBJECT_URL_MAX_AGE_MS + 1);
        const state = () => exported._getObjectURLLifecycleState().trackedUrls;
"""


def _run(case_js: str) -> Any:
    return json.loads(_run_node(_image_upload_harness(_HELPERS + case_js)))


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestAPictureInUseKeepsItsUrl(unittest.TestCase):
    def test_a_picture_in_the_composer(self) -> None:
        result = _run(
            """
            const url = exported.createObjectURL({ name: 'a.png' });
            inContext('selectedImages = [' + JSON.stringify(pictureOf(1, url)) + ']');
            later();
            const removed = exported.cleanupExpiredObjectURLs();
            process.stdout.write(JSON.stringify({
              removed, revoked: sandbox.__revokedUrls, tracked: state(),
            }));
            """
        )
        assert result == {"removed": 0, "revoked": [], "tracked": ["blob:test-1"]}

    def test_a_picture_parked_for_another_task(self) -> None:
        result = _run(
            """
            const url = exported.createObjectURL({ name: 'a.png' });
            sandbox.taskImages = { 'task-b': [pictureOf(1, url)] };
            later();
            const removed = exported.cleanupExpiredObjectURLs();
            process.stdout.write(JSON.stringify({
              removed, revoked: sandbox.__revokedUrls, tracked: state(),
            }));
            """
        )
        assert result == {"removed": 0, "revoked": [], "tracked": ["blob:test-1"]}

    def test_the_picture_of_the_composer_and_its_parked_copy_share_one_url(
        self,
    ) -> None:
        # Switching back to a task makes the composer's items copies of the parked ones.
        result = _run(
            """
            const url = exported.createObjectURL({ name: 'a.png' });
            inContext('selectedImages = [' + JSON.stringify(pictureOf(1, url)) + ']');
            sandbox.taskImages = { 'task-a': [pictureOf(1, url)] };
            later();
            const removed = exported.cleanupExpiredObjectURLs();
            process.stdout.write(JSON.stringify({
              removed, revoked: sandbox.__revokedUrls, tracked: state(),
            }));
            """
        )
        assert result == {"removed": 0, "revoked": [], "tracked": ["blob:test-1"]}

    def test_it_is_still_kept_at_every_later_pass(self) -> None:
        result = _run(
            """
            const url = exported.createObjectURL({ name: 'a.png' });
            inContext('selectedImages = [' + JSON.stringify(pictureOf(1, url)) + ']');
            const removed = [];
            for (let hours = 1; hours <= 3; hours += 1) {
              sandbox.__setNow(1700000000000 + hours * 3600 * 1000);
              removed.push(exported.cleanupExpiredObjectURLs());
            }
            // the page becomes visible again: the same net runs
            sandbox.__documentListeners.visibilitychange[0]();
            process.stdout.write(JSON.stringify({
              removed, revoked: sandbox.__revokedUrls, tracked: state(),
            }));
            """
        )
        assert result == {
            "removed": [0, 0, 0],
            "revoked": [],
            "tracked": ["blob:test-1"],
        }


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestWhatNobodyUsesStillExpires(unittest.TestCase):
    def test_a_url_no_picture_holds(self) -> None:
        result = _run(
            """
            exported.createObjectURL({ name: 'a.png' });
            later();
            const removed = exported.cleanupExpiredObjectURLs();
            process.stdout.write(JSON.stringify({
              removed, revoked: sandbox.__revokedUrls, tracked: state(),
            }));
            """
        )
        assert result == {"removed": 1, "revoked": ["blob:test-1"], "tracked": []}

    def test_only_the_unused_urls_of_a_mix_are_revoked(self) -> None:
        result = _run(
            """
            const kept = exported.createObjectURL({ name: 'kept.png' });
            const parked = exported.createObjectURL({ name: 'parked.png' });
            const parkedToo = exported.createObjectURL({ name: 'parked-too.png' });
            const closed = exported.createObjectURL({ name: 'closed.png' });
            const decoded = exported.createObjectURL({ name: 'decoded.png' });
            inContext('selectedImages = [' + JSON.stringify(pictureOf(1, kept)) + ']');
            sandbox.taskImages = {
              'task-b': [pictureOf(2, parked)],
              'task-c': [pictureOf(3, parkedToo)],
            };
            later();
            const removed = exported.cleanupExpiredObjectURLs();
            process.stdout.write(JSON.stringify({
              removed, revoked: sandbox.__revokedUrls, tracked: state(),
            }));
            """
        )
        assert result == {
            "removed": 2,
            "revoked": ["blob:test-4", "blob:test-5"],
            "tracked": ["blob:test-1", "blob:test-2", "blob:test-3"],
        }

    def test_a_url_expires_at_the_next_pass_once_its_picture_is_gone(self) -> None:
        # The composer emptied without revoking (a task switch, a task that closed): the
        # net still reclaims the URL, one pass after nobody holds it any more.
        result = _run(
            """
            const url = exported.createObjectURL({ name: 'a.png' });
            inContext('selectedImages = [' + JSON.stringify(pictureOf(1, url)) + ']');
            sandbox.taskImages = { 'task-a': [pictureOf(1, url)] };
            later();
            const whileHeld = exported.cleanupExpiredObjectURLs();
            inContext('selectedImages = []');
            const afterEmptied = exported.cleanupExpiredObjectURLs();
            delete sandbox.taskImages['task-a'];
            const afterClosed = exported.cleanupExpiredObjectURLs();
            process.stdout.write(JSON.stringify({
              whileHeld, afterEmptied, afterClosed,
              revoked: sandbox.__revokedUrls, tracked: state(),
            }));
            """
        )
        assert result == {
            "whileHeld": 0,
            "afterEmptied": 0,
            "afterClosed": 1,
            "revoked": ["blob:test-1"],
            "tracked": [],
        }

    def test_a_url_that_is_not_old_enough_is_left_alone(self) -> None:
        result = _run(
            """
            exported.createObjectURL({ name: 'a.png' });
            sandbox.__setNow(1700000000000 + exported.OBJECT_URL_MAX_AGE_MS);
            const removed = exported.cleanupExpiredObjectURLs();
            process.stdout.write(JSON.stringify({
              removed, revoked: sandbox.__revokedUrls, tracked: state(),
            }));
            """
        )
        assert result == {"removed": 0, "revoked": [], "tracked": ["blob:test-1"]}


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestTheScanOfThePicturesIsRobust(unittest.TestCase):
    def test_holes_empty_slots_and_odd_entries_are_skipped(self) -> None:
        result = _run(
            """
            const url = exported.createObjectURL({ name: 'a.png' });
            const stale = exported.createObjectURL({ name: 'stale.png' });
            const holey = new Array(3);
            holey[2] = pictureOf(1, url);
            inContext('selectedImages = [null, undefined, {}, { previewUrl: 5 }]');
            sandbox.taskImages = {
              'task-a': holey,
              'task-b': undefined,
              'task-c': 'not a list',
              'task-d': [null, { id: 4 }],
            };
            later();
            let thrown = null;
            let removed = null;
            try { removed = exported.cleanupExpiredObjectURLs(); } catch (e) { thrown = String(e); }
            process.stdout.write(JSON.stringify({
              thrown, removed, revoked: sandbox.__revokedUrls, tracked: state(),
            }));
            """
        )
        assert result == {
            "thrown": None,
            "removed": 1,
            "revoked": ["blob:test-2"],
            "tracked": ["blob:test-1"],
        }

    def test_no_list_of_parked_pictures_at_all(self) -> None:
        # The page that has no multi-task script (and the tests) has no `taskImages`.
        result = _run(
            """
            const url = exported.createObjectURL({ name: 'a.png' });
            inContext('selectedImages = [' + JSON.stringify(pictureOf(1, url)) + ']');
            later();
            const typeofTaskImages = inContext('typeof taskImages');
            const removed = exported.cleanupExpiredObjectURLs();
            process.stdout.write(JSON.stringify({
              typeofTaskImages, removed, revoked: sandbox.__revokedUrls,
            }));
            """
        )
        assert result == {"typeofTaskImages": "undefined", "removed": 0, "revoked": []}

    def test_the_pass_does_not_use_the_iteration_helpers_the_other_loops_avoid(
        self,
    ) -> None:
        # R596 runs the expired pass with Set/Map/Array.prototype.forEach disabled; so does this.
        result = _run(
            """
            const url = exported.createObjectURL({ name: 'a.png' });
            exported.createObjectURL({ name: 'b.png' });
            inContext('selectedImages = [' + JSON.stringify(pictureOf(1, url)) + ']');
            inContext(`
              Set.prototype.forEach = Map.prototype.forEach = Array.prototype.forEach = function () {
                throw new Error('forEach is not allowed');
              };
            `);
            later();
            let thrown = null;
            let removed = null;
            try { removed = exported.cleanupExpiredObjectURLs(); } catch (e) { thrown = String(e); }
            process.stdout.write(JSON.stringify({
              thrown, removed, revoked: sandbox.__revokedUrls,
            }));
            """
        )
        assert result == {"thrown": None, "removed": 1, "revoked": ["blob:test-2"]}


class TestTheNetAsksWhoUsesTheUrl(unittest.TestCase):
    def test_the_expired_pass_looks_at_the_pictures_before_it_revokes(self) -> None:
        source = _read_source()
        start = source.index("function cleanupExpiredObjectURLs(")
        body = source[start : source.index("\nfunction startPeriodicCleanup", start)]
        assert "_previewUrlsInUse()" in body, body
        assert body.index("_previewUrlsInUse()") < body.index("revokeObjectURL("), body
