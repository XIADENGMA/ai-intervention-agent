"""R1019 — picking pictures shows that something is happening, and says why when nothing was added.

Why this exists
---------------
Three things the person who picks pictures could not see on the page of the Web UI:

1. **Nothing shows while the pictures are processed.**  ``addImageToList`` puts a placeholder
   with a spinner into the strip (``renderImagePreview(item, true)``), but the strip itself,
   ``#image-preview-container``, is only shown by ``updateImagePreviewVisibility()``, and that was
   called only when the *whole batch* was finished.  A large photo takes a second or more to
   shrink, ten of them take several seconds (three at a time, with a pause between the groups):
   all that time the spinner sat in a hidden container, so picking a file looked as if nothing
   had happened.  The strip is now shown as soon as the first placeholder is in it.

2. **A batch of which nothing was added did not say why.**  Every refused file shows its own
   reason for an instant, then the summary replaces it: ``Processed: 0/5 files successful``.  The
   reason ("unsupported format", "file too large", "at most 10 images") was lost, so five PDFs or
   a full gallery gave the same unexplained message.  (A single file already repeated its reason,
   R736/R950.)  ``addImageToList`` now remembers the reason of each file it refuses (per file, so
   uploads that overlap cannot mix them up) and a batch with no file added names the distinct
   reasons, at most three, in the order of the files: ``status.batchFailed``.  A batch with at
   least one file added keeps its count message, and a batch that was only cancelled (no reasons)
   keeps it as well.

3. **The placeholder could not be seen in the light theme.**  The tile, the label ("Processing...")
   and the ring of the spinner were drawn with white at a low opacity, for the dark theme only: on
   the light card the label was 1.02:1 and the ring 1.01:1, so the moment the strip is shown
   (part 1) all there was to see was a small orange arc.  The light theme now gets its own colours:
   the label is 6.05:1 (WCAG AA asks for 4.5:1) and the ring 1.4:1.  The dark theme is as it was.

Pattern: C (runtime) — the real ``image-upload.js`` in a Node ``vm``, with a live ``FileList``
stand-in (R736) and a strip that records every state it takes; the colours are worked out from
``main.css`` for each theme like R979 does.
"""

from __future__ import annotations

import json
import re
import shutil
from pathlib import Path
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
    _status_summary,
)
from tests.test_white_on_orange_contrast_r979 import (
    _css,
    _over,
    _ratio,
    _resolve,
    _rules,
    _solid,
    _theme,
)

needs_node = pytest.mark.skipif(
    shutil.which("node") is None, reason="node runtime unavailable"
)

REPO_ROOT = Path(__file__).resolve().parent.parent
LOCALES = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "locales"

_MORE_EXPORTS = """
          + '\\nglobalThis.__selectedImages = function () { return selectedImages; };'
          + '\\nglobalThis.__clearAllImages = function () { clearAllImages(); };'"""

_MORE_PRELUDE = """
        // Live list of file-like objects; ``spec`` may set name, type and size.
        function makeFiles(specs) {
          const list = { length: specs.length };
          specs.forEach((spec, index) => {
            list[index] = {
              name: spec.name,
              type: spec.type || 'image/png',
              size: spec.size === undefined ? 2048 : spec.size,
              lastModified: index + 1,
            };
          });
          return list;
        }

        // The strip of the page: hidden to begin with, like the template; every state is recorded.
        function installStrip() {
          const classes = new Set(['hidden']);
          const states = [];
          const note = () => states.push(classes.has('visible') && !classes.has('hidden'));
          const strip = {
            classList: {
              add(name) { classes.add(name); note(); },
              remove(name) { classes.delete(name); note(); },
            },
          };
          const counter = { textContent: '' };
          sandbox.document.getElementById = (id) => {
            if (id === 'image-preview-container') return strip;
            if (id === 'image-count') return counter;
            return null;
          };
          return {
            shown: () => classes.has('visible') && !classes.has('hidden'),
            count: () => counter.textContent,
            everShown: () => states.includes(true),
          };
        }

        async function flush() {
          for (let i = 0; i < 30; i += 1) await Promise.resolve();
        }

        // A compression that never finishes by itself: calls wait in ``waiting`` until released.
        function holdCompression() {
          const waiting = [];
          let holding = true;
          sandbox.__setCompressImage((file) => {
            if (!holding) return Promise.resolve({ size: 1024 });
            return new Promise((resolve, reject) => waiting.push({ resolve, reject }));
          });
          return {
            waiting: () => waiting.length,
            releaseAll() {
              holding = false;
              waiting.splice(0).forEach((entry) => entry.resolve({ size: 1024 }));
            },
            failAll(message) {
              holding = false;
              waiting.splice(0).forEach((entry) => entry.reject(new Error(message)));
            },
          };
        }

        function allFilesAsText(count) {
          return Array.from({ length: count }, (_, index) => ({
            name: `notes-${index + 1}.txt`,
            type: 'text/plain',
          }));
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


def _parse(message: str) -> dict[str, Any]:
    """The sandbox ``t()`` returns ``{"key":..., "params":...}`` as JSON text."""
    return json.loads(message)


def _error_messages(calls: list[dict[str, Any]]) -> list[str]:
    """What the page showed for each refused file, in order (the summary is the last call)."""
    errors = [call["message"] for call in calls if call["kind"] == "error"]
    return errors[:-1]


def _summaries(calls: list[dict[str, Any]], key: str) -> list[dict[str, Any]]:
    return [
        _status_summary(call)["params"]
        for call in calls
        if call["message"].startswith('{"key":"')
        and _status_summary(call)["key"] == key
    ]


@needs_node
class TestTheStripShowsWhilePicturesAreProcessed:
    def test_one_picture_shows_the_strip_while_it_is_compressed(self) -> None:
        got = _run(
            """
            const strip = installStrip();
            const compression = holdCompression();
            const upload = sandbox.__handleFileUpload(makeFiles([{ name: 'photo.png' }]));
            await flush();
            const whileProcessing = { shown: strip.shown(), count: strip.count() };
            compression.releaseAll();
            await drive(upload);
            process.stdout.write(JSON.stringify({
              whileProcessing,
              after: { shown: strip.shown(), count: strip.count() },
            }));
            """
        )
        assert got["whileProcessing"] == {"shown": True, "count": 1}
        assert got["after"] == {"shown": True, "count": 1}

    def test_a_batch_shows_the_strip_before_the_first_picture_is_done(self) -> None:
        got = _run(
            """
            const strip = installStrip();
            const compression = holdCompression();
            const upload = sandbox.__handleFileUpload(makeFiles([
              { name: 'a.png' }, { name: 'b.png' }, { name: 'c.png' }, { name: 'd.png' },
            ]));
            await flush();
            const whileProcessing = {
              shown: strip.shown(), count: strip.count(), started: compression.waiting(),
            };
            compression.releaseAll();
            await drive(upload);
            process.stdout.write(JSON.stringify({
              whileProcessing,
              after: { shown: strip.shown(), count: strip.count() },
            }));
            """
        )
        # Probe validity: three are being compressed at once (the concurrency of the page).
        assert got["whileProcessing"] == {"shown": True, "count": 3, "started": 3}
        assert got["after"] == {"shown": True, "count": 4}

    def test_a_picture_that_cannot_be_processed_takes_the_strip_away_again(
        self,
    ) -> None:
        got = _run(
            """
            const strip = installStrip();
            const compression = holdCompression();
            const upload = sandbox.__handleFileUpload(makeFiles([{ name: 'broken.png' }]));
            await flush();
            const whileProcessing = strip.shown();
            compression.failAll('cannot decode');
            await drive(upload);
            process.stdout.write(JSON.stringify({
              whileProcessing,
              after: { shown: strip.shown(), count: strip.count() },
            }));
            """
        )
        assert got["whileProcessing"] is True
        assert got["after"] == {"shown": False, "count": 0}

    def test_a_refused_picture_never_shows_the_strip(self) -> None:
        got = _run(
            """
            const strip = installStrip();
            await drive(sandbox.__handleFileUpload(makeFiles([
              { name: 'notes.txt', type: 'text/plain' },
            ])));
            process.stdout.write(JSON.stringify({
              ever: strip.everShown(), shown: strip.shown(),
            }));
            """
        )
        assert got == {"ever": False, "shown": False}

    def test_an_empty_strip_is_not_left_showing_while_a_batch_waits(self) -> None:
        got = _run(
            """
            const strip = installStrip();
            // The first three fail at once; the fourth waits for the pause between the groups.
            sandbox.__setCompressImage((file) =>
              file.name === 'late.png'
                ? new Promise(() => {})
                : Promise.reject(new Error('cannot decode')));
            sandbox.__handleFileUpload(makeFiles([
              { name: 'a.png' }, { name: 'b.png' }, { name: 'c.png' }, { name: 'late.png' },
            ]));
            await flush();
            process.stdout.write(JSON.stringify({
              pauses: sandbox.__timers.filter((t) => t.delay === 50 && !t.fired).length,
              ever: strip.everShown(),
              shown: strip.shown(),
              count: strip.count(),
            }));
            """
        )
        # Probe validity: the three pictures were shown while they were processed (never on the
        # old code), and the batch is now in its pause with nothing in the strip.
        assert got["pauses"] == 1
        assert got["ever"] is True
        assert got["count"] == 0
        assert got["shown"] is False

    def test_control_a_refused_picture_leaves_the_strip_of_the_others(self) -> None:
        got = _run(
            """
            const strip = installStrip();
            sandbox.__setCompressImage(async () => ({ size: 1024 }));
            await drive(sandbox.__handleFileUpload(makeFiles([{ name: 'kept.png' }])));
            await drive(sandbox.__handleFileUpload(makeFiles([
              { name: 'notes.txt', type: 'text/plain' },
            ])));
            process.stdout.write(JSON.stringify({
              shown: strip.shown(), count: strip.count(),
            }));
            """
        )
        assert got == {"shown": True, "count": 1}

    def test_clearing_the_pictures_while_they_are_processed_hides_the_strip(
        self,
    ) -> None:
        got = _run(
            """
            const strip = installStrip();
            const compression = holdCompression();
            const upload = sandbox.__handleFileUpload(makeFiles([{ name: 'photo.png' }]));
            await flush();
            const before = strip.shown();
            sandbox.__clearAllImages();
            const cleared = { shown: strip.shown(), count: strip.count() };
            compression.releaseAll();
            await drive(upload);
            process.stdout.write(JSON.stringify({
              before,
              cleared,
              after: { shown: strip.shown(), count: strip.count() },
            }));
            """
        )
        assert got["before"] is True
        assert got["cleared"] == {"shown": False, "count": 0}
        # The picture that was cancelled is not added behind the user's back.
        assert got["after"] == {"shown": False, "count": 0}


@needs_node
class TestABatchWithNothingAddedSaysWhy:
    def test_five_pictures_of_one_refused_format_name_the_reason_once(self) -> None:
        got = _run(
            """
            await drive(sandbox.__handleFileUpload(makeFiles(allFilesAsText(5))));
            process.stdout.write(JSON.stringify({ statusCalls: sandbox.__statusCalls }));
            """
        )
        calls = got["statusCalls"]
        shown = _error_messages(calls)
        assert len(shown) == 5
        assert len(set(shown)) == 1
        assert _parse(shown[0])["key"] == "validation.unsupportedFormat"
        assert (_status_summary(calls[-1]), calls[-1]["kind"]) == (
            {
                "key": "status.batchFailed",
                "params": {"total": 5, "reasons": shown[0]},
            },
            "error",
        )

    def test_different_reasons_are_named_in_the_order_of_the_files(self) -> None:
        got = _run(
            """
            await drive(sandbox.__handleFileUpload(makeFiles([
              { name: 'notes.txt', type: 'text/plain' },
              { name: 'huge.png', size: 11 * 1024 * 1024 },
              { name: 'paper.pdf', type: 'application/pdf' },
            ])));
            process.stdout.write(JSON.stringify({ statusCalls: sandbox.__statusCalls }));
            """
        )
        calls = got["statusCalls"]
        shown = _error_messages(calls)
        assert [_parse(message)["key"] for message in shown] == [
            "validation.unsupportedFormat",
            "validation.fileSizeExceeded",
            "validation.unsupportedFormat",
        ]
        assert len(set(shown)) == 3
        assert _status_summary(calls[-1])["params"] == {
            "total": 3,
            "reasons": "; ".join(shown),
        }

    def test_more_than_three_reasons_are_cut_after_the_third(self) -> None:
        got = _run(
            """
            await drive(sandbox.__handleFileUpload(makeFiles([
              { name: 'notes.txt', type: 'text/plain' },
              { name: 'paper.pdf', type: 'application/pdf' },
              { name: 'huge.png', size: 11 * 1024 * 1024 },
              { name: 'x'.repeat(300) + '.png' },
              { name: 'more.txt', type: 'text/plain' },
            ])));
            process.stdout.write(JSON.stringify({ statusCalls: sandbox.__statusCalls }));
            """
        )
        calls = got["statusCalls"]
        shown = _error_messages(calls)
        assert len(shown) == 5
        assert len(set(shown)) == 4  # the fifth repeats the first
        assert _status_summary(calls[-1])["params"] == {
            "total": 5,
            "reasons": "; ".join(shown[:3]) + "; …",
        }

    def test_a_full_gallery_says_so_once(self) -> None:
        got = _run(
            """
            const list = sandbox.__selectedImages();
            for (let index = 0; index < 10; index += 1) {
              list.push({ id: index + 0.5, name: `have-${index}.png`, size: 1, lastModified: 99 + index });
            }
            await drive(sandbox.__handleFileUpload(makeFiles([
              { name: 'a.png' }, { name: 'b.png' }, { name: 'c.png' },
            ])));
            process.stdout.write(JSON.stringify({ statusCalls: sandbox.__statusCalls }));
            """
        )
        calls = got["statusCalls"]
        shown = _error_messages(calls)
        assert len(shown) == 3 and len(set(shown)) == 1
        assert _parse(shown[0]) == {
            "key": "status.maxImages",
            "params": {"count": 10},
        }
        assert _status_summary(calls[-1])["params"] == {
            "total": 3,
            "reasons": shown[0],
        }

    def test_pictures_that_are_already_there_say_so_once(self) -> None:
        got = _run(
            """
            const list = sandbox.__selectedImages();
            list.push({ id: 1.5, name: 'a.png', size: 2048, lastModified: 1 });
            list.push({ id: 2.5, name: 'b.png', size: 2048, lastModified: 2 });
            await drive(sandbox.__handleFileUpload(makeFiles([
              { name: 'a.png' }, { name: 'b.png' },
            ])));
            process.stdout.write(JSON.stringify({ statusCalls: sandbox.__statusCalls }));
            """
        )
        calls = got["statusCalls"]
        shown = _error_messages(calls)
        assert len(shown) == 2 and len(set(shown)) == 1
        assert _parse(shown[0])["key"] == "status.imageDuplicate"
        assert (_status_summary(calls[-1]), calls[-1]["kind"]) == (
            {
                "key": "status.batchFailed",
                "params": {"total": 2, "reasons": shown[0]},
            },
            "error",
        )

    def test_pictures_that_fail_after_a_task_switch_keep_their_reason(self) -> None:
        got = _run(
            """
            const compression = holdCompression();
            const upload = sandbox.__handleFileUpload(makeFiles([
              { name: 'a.png' }, { name: 'b.png' },
            ]));
            await flush();
            // A task switch parks the composer: the items are no longer listed, and copies of
            // them wait in the images of the other task (R945).
            const ids = sandbox.__selectedImages().map((image) => image.id);
            sandbox.__clearSelected();
            sandbox.taskImages = { other: ids.map((id) => ({ id })) };
            compression.failAll('cannot decode');
            await drive(upload);
            process.stdout.write(JSON.stringify({
              ids: ids.length, statusCalls: sandbox.__statusCalls,
            }));
            """
        )
        # Probe validity: both pictures were being processed when the switch came.
        assert got["ids"] == 2
        calls = got["statusCalls"]
        assert (_status_summary(calls[-1]), calls[-1]["kind"]) == (
            {
                "key": "status.batchFailed",
                "params": {"total": 2, "reasons": "cannot decode"},
            },
            "error",
        )

    def test_pictures_that_cannot_be_decoded_give_the_reason_of_the_failure(
        self,
    ) -> None:
        got = _run(
            """
            const compression = holdCompression();
            const upload = sandbox.__handleFileUpload(makeFiles([
              { name: 'a.png' }, { name: 'b.png' },
            ]));
            await flush();
            compression.failAll('cannot decode');
            await drive(upload);
            process.stdout.write(JSON.stringify({ statusCalls: sandbox.__statusCalls }));
            """
        )
        calls = got["statusCalls"]
        assert (_status_summary(calls[-1]), calls[-1]["kind"]) == (
            {
                "key": "status.batchFailed",
                "params": {"total": 2, "reasons": "cannot decode"},
            },
            "error",
        )

    def test_uploads_that_overlap_keep_their_reasons_apart(self) -> None:
        got = _run(
            """
            const compression = holdCompression();
            const first = sandbox.__handleFileUpload(makeFiles([
              { name: 'p1.png' }, { name: 'p2.png' },
            ]));
            await flush();
            const second = sandbox.__handleFileUpload(makeFiles(allFilesAsText(2)));
            await flush();
            compression.failAll('cannot decode');
            await drive(first);
            await drive(second);
            process.stdout.write(JSON.stringify({ statusCalls: sandbox.__statusCalls }));
            """
        )
        calls = got["statusCalls"]
        refused = _error_messages(calls)
        reasons = _summaries(calls, "status.batchFailed")
        assert len(reasons) == 2
        by_reason = {entry["reasons"]: entry for entry in reasons}
        assert set(by_reason) == {"cannot decode", refused[0]}
        assert all(entry["total"] == 2 for entry in reasons)

    def test_the_reasons_of_one_upload_do_not_come_back_in_the_next(self) -> None:
        got = _run(
            """
            await drive(sandbox.__handleFileUpload(makeFiles(allFilesAsText(2))));
            const afterFirst = sandbox.__statusCalls.length;
            await drive(sandbox.__handleFileUpload(makeFiles([
              { name: 'huge-1.png', size: 11 * 1024 * 1024 },
              { name: 'huge-2.png', size: 12 * 1024 * 1024 },
            ])));
            process.stdout.write(JSON.stringify({
              afterFirst, statusCalls: sandbox.__statusCalls,
            }));
            """
        )
        calls = got["statusCalls"]
        first_summary = _status_summary(calls[got["afterFirst"] - 1])
        second_summary = _status_summary(calls[-1])
        assert first_summary["key"] == second_summary["key"] == "status.batchFailed"
        assert "unsupportedFormat" in first_summary["params"]["reasons"]
        assert "unsupportedFormat" not in second_summary["params"]["reasons"]
        assert "fileSizeExceeded" in second_summary["params"]["reasons"]

    def test_a_file_that_is_picked_again_does_not_bring_back_an_old_reason(
        self,
    ) -> None:
        got = _run(
            """
            const files = makeFiles(allFilesAsText(2));
            await drive(sandbox.__handleFileUpload(files));
            // The same objects again, now acceptable, and the user cancels both at once.
            files[0].type = 'image/png';
            files[1].type = 'image/png';
            const compression = holdCompression();
            const upload = sandbox.__handleFileUpload(files);
            await flush();
            sandbox.__clearAllImages();
            compression.releaseAll();
            await drive(upload);
            process.stdout.write(JSON.stringify({ statusCalls: sandbox.__statusCalls }));
            """
        )
        calls = got["statusCalls"]
        assert (_status_summary(calls[-1]), calls[-1]["kind"]) == (
            {"key": "status.batchComplete", "params": {"successful": 0, "total": 2}},
            "error",
        )

    def test_control_a_batch_with_one_picture_added_keeps_the_count(self) -> None:
        got = _run(
            """
            sandbox.__setCompressImage(async () => ({ size: 1024 }));
            await drive(sandbox.__handleFileUpload(makeFiles([
              { name: 'a.png' },
              { name: 'notes.txt', type: 'text/plain' },
              { name: 'c.png' },
            ])));
            process.stdout.write(JSON.stringify({ statusCalls: sandbox.__statusCalls }));
            """
        )
        calls = got["statusCalls"]
        assert (_status_summary(calls[-1]), calls[-1]["kind"]) == (
            {"key": "status.batchComplete", "params": {"successful": 2, "total": 3}},
            "success",
        )

    def test_control_a_batch_that_was_only_cancelled_keeps_the_count(self) -> None:
        got = _run(
            """
            const compression = holdCompression();
            const upload = sandbox.__handleFileUpload(makeFiles([
              { name: 'a.png' }, { name: 'b.png' },
            ]));
            await flush();
            sandbox.__clearAllImages();
            compression.releaseAll();
            await drive(upload);
            process.stdout.write(JSON.stringify({ statusCalls: sandbox.__statusCalls }));
            """
        )
        calls = got["statusCalls"]
        assert (_status_summary(calls[-1]), calls[-1]["kind"]) == (
            {"key": "status.batchComplete", "params": {"successful": 0, "total": 2}},
            "error",
        )


class TestTheMessageExistsInEveryLanguage:
    @pytest.mark.parametrize("locale", ["en", "zh-CN", "zh-TW"])
    def test_status_batch_failed_takes_the_total_and_the_reasons(
        self, locale: str
    ) -> None:
        data = json.loads((LOCALES / f"{locale}.json").read_text(encoding="utf-8"))
        text = data["status"]["batchFailed"]
        assert "{{total}}" in text
        assert "{{reasons}}" in text


CSS_PATH = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "css" / "main.css"
AA = 4.5
# The dark theme's label was never AA (3.95:1 on its tile) and is left as designed: the control only
# keeps it from getting less readable.
LABEL_MINIMUM = {"light": AA, "dark": 3.9}
RING_VISIBLE = 1.2
TILE_VISIBLE = 1.05


def _merged(css: str, selector: str) -> dict[str, str]:
    merged: dict[str, str] = {}
    for found, decls in _rules(css):
        if found == selector:
            merged.update(decls)
    return merged


def _first(css: str, selector: str) -> dict[str, str]:
    """The first rule of ``selector``: the base one (later ones sit in media queries)."""
    for found, decls in _rules(css):
        if found == selector:
            return dict(decls)
    raise AssertionError(f"no rule for {selector}")


def _for_theme(css: str, theme: str, selector: str) -> dict[str, str]:
    """The declarations of ``selector`` in ``theme``: the base rule, then the light rule."""
    rule = _first(css, selector)
    if theme == "light":
        rule.update(_merged(css, f'[data-theme="light"] {selector}'))
    return rule


def _card(css: str, theme: str) -> tuple[float, float, float]:
    """The colour of the card of the page, which the strip sits on."""
    env = _theme(css, theme)
    body = _solid(_resolve(_for_theme(css, theme, "body")["background"], env))
    container = _for_theme(css, theme, ".container")["background"]
    return _over(_resolve(container, env), body)


def _tile(css: str, theme: str) -> tuple[float, float, float]:
    """The colour of a placeholder tile: the card, then the layers of the strip on it."""
    env = _theme(css, theme)
    strongest_stop_of_the_strip = "rgba(255, 255, 255, 0.06)"
    below = _over(strongest_stop_of_the_strip, _card(css, theme))
    item = _for_theme(css, theme, ".image-preview-item")["background"]
    below = _over(_resolve(item, env), below)
    loading = _for_theme(css, theme, ".image-loading")["background"]
    return _over(_resolve(loading, env), below)


class TestThePlaceholderCanBeSeenInBothThemes:
    @pytest.mark.parametrize("theme", ["light", "dark"])
    def test_the_label_can_be_read(self, theme: str) -> None:
        css = _css()
        env = _theme(css, theme)
        tile = _tile(css, theme)
        label = _for_theme(css, theme, ".image-loading")["color"]
        ratio = _ratio(_over(_resolve(label, env), tile), tile)
        assert ratio >= LABEL_MINIMUM[theme], (
            f"label is {ratio:.2f}:1 on the {theme} tile"
        )

    @pytest.mark.parametrize("theme", ["light", "dark"])
    def test_the_tile_can_be_told_from_the_card(self, theme: str) -> None:
        css = _css()
        ratio = _ratio(_tile(css, theme), _card(css, theme))
        assert ratio >= TILE_VISIBLE, f"tile is {ratio:.2f}:1 on the {theme} card"

    @pytest.mark.parametrize("theme", ["light", "dark"])
    def test_the_ring_can_be_told_from_the_tile(self, theme: str) -> None:
        css = _css()
        env = _theme(css, theme)
        tile = _tile(css, theme)
        spinner = _for_theme(css, theme, ".loading-spinner")
        # The base rule gives the ring as ``border: 2px solid <colour>``; the light rule
        # replaces just the colour.
        base_ring = re.search(r"solid\s+(.+)$", spinner["border"])
        assert base_ring, spinner["border"]
        track = spinner.get("border-color") or base_ring.group(1)
        ratio = _ratio(_over(_resolve(track, env), tile), tile)
        assert ratio >= RING_VISIBLE, f"ring is {ratio:.2f}:1 on the {theme} tile"

    @pytest.mark.parametrize("theme", ["light", "dark"])
    def test_control_the_arc_is_the_brand_orange(self, theme: str) -> None:
        css = _css()
        spinner = _for_theme(css, theme, ".loading-spinner")
        arc = spinner.get("border-top-color") or spinner["border-top"]
        assert "#d97757" in arc.lower()
