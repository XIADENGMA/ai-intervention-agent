r"""R1101: the settings panel of the VS Code extension edits the sentences of the loop (R1099, R1100).

R1099 let the loop say different sentences, and R1100 gave the settings page of the Web UI two folds for
them: "Follow-up sentences" (a mode select and a list of texts, what the AI reads in round 2, 3, ... when
nobody answers) and "Suffix by kind of task" (a list of lines of three boxes, the suffix that depends on the
loop phase and the tab name of the task).  The settings panel of the extension, the other screen that edits
the feedback settings, still had the countdown, the resubmit prompt and the suffix, so a person who works in
the editor had to leave it for ``config.toml`` or the browser.  The panel has the same two folds now, in its
Feedback group.

What this module runs and reads:

* the real ``webview-helpers.js`` (it holds the readers and the table of the two lists, so the panel and the
  tests share one copy) and ``webview-settings-ui.js`` in Node, with a stand-in for the elements of the panel
  that can hold children, attributes, listeners and focus, and a server stand-in that records every request;
* the real markup in ``webview.ts``, ``webview.css`` and the locales, read as the webview would;
* the Python readers of ``prompt_switching.py`` and the real ``settings-manager.js`` of the Web UI, which the
  panel has to agree with.

What it pins:

* (A) The readers.  The three readers of the panel do what ``prompt_switching.py`` does, sample by sample and
  for every code point of the basic plane (the white space is that of Python's ``strip()``, which JavaScript's
  ``\s`` is not); a limit counts code points, not UTF-16 units; what a reader returns is always something the
  server accepts, so one box can never make the server refuse a save (a refused value is a 400 for the whole
  save, and the panel saves by itself, so one wrong box would stop every other setting from being saved); and
  the panel and the page of the Web UI answer alike for every sample.
* (B) The script.  Loading reads the three keys through the readers (an old server, a hand-written file and a
  failing server give the defaults or leave the editor closed).  The editor is closed until the server has
  answered once: a row added to a list that was never read would replace the server's list with that one row
  at the next save.  An answer that comes after the person changed a list or the mode does not draw over the
  change, and an edit of some other box does not stop the lists from being drawn.  The rows are drawn with
  their titles, labels, limits and the state of every button; a typed value is read the way the server will
  keep it and saved with the other boxes of the feedback group in one request; a row moves, goes away and is
  added with the focus where a keyboard user expects it, and an empty row, which the server would not keep,
  saves nothing; the mode select saves a mode and only a mode; closing the settings sends what is waiting;
  switching the language writes the texts of the rows again without rebuilding them.  Without
  ``webview-helpers.js`` the folds are hidden and nothing is sent.
* (C) The markup, the texts, the style and the documents.  Two closed ``<details>`` in the feedback group,
  each after the box it belongs to, with a list described by its note, an add button, a status that counts
  and a badge that is hidden until there is a row; every key the panel uses is in the three locales (and in
  the pseudo locale and the types file) with the same placeholders, and says what the page of the Web UI
  says; the style draws one arrow, keeps a focus ring, guards the hover of a button that cannot be used, and
  every class the markup and the script use has a rule; both configuration pages and both READMEs name the
  folds the way the panel does.

Pattern: A (panel vs. readers and vs. page) + B (behaviour of the real scripts) + C (markup and texts).
"""

from __future__ import annotations

import json
import re
import subprocess
from pathlib import Path
from typing import Any

import pytest

from ai_intervention_agent import prompt_switching, task_constants
from tests.test_prompt_switching_page_r1100 import (
    FOLLOWUP_SAMPLES,
    MODE_SAMPLES,
    PAGE_PRESETS,
    PRESET_SAMPLES,
    resolve,
    run_page,
)
from tests.test_settings_manager_backend_sync_queue_r452 import _node_available
from tests.test_vscode_settings_autosave_controller_lifecycle_r452 import (
    _settings_harness,
)

REPO_ROOT = Path(__file__).resolve().parents[1]
VSCODE = REPO_ROOT / "packages" / "vscode"
WEBVIEW_TS = VSCODE / "webview.ts"
WEBVIEW_CSS = VSCODE / "webview.css"
HELPERS_JS = VSCODE / "webview-helpers.js"
SETTINGS_UI_JS = VSCODE / "webview-settings-ui.js"
I18N_TYPES = VSCODE / "i18n-keys.d.ts"
PANEL_LOCALES = VSCODE / "locales"
WEB_LOCALES = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "locales"
CONFIGURATION_DOCS = (
    REPO_ROOT / "docs" / "configuration.md",
    REPO_ROOT / "docs" / "configuration.zh-CN.md",
)
READMES = (VSCODE / "README.md", VSCODE / "README.zh-CN.md")
LANGUAGES = ("en", "zh-CN", "zh-TW")
CJK = re.compile(r"[\u4e00-\u9fff]")

needs_node = pytest.mark.skipif(
    not _node_available(), reason="node runtime unavailable"
)

# The keys of the panel (``settings.feedback.<name>``) and the keys of the page of the Web UI
# (``settings.<name>``) that say the same thing.
PROMPT_KEYS = (
    "followupsSummary",
    "followupsIntro",
    "resubmitMode",
    "resubmitModeEscalate",
    "resubmitModeRotate",
    "resubmitModeHint",
    "followupRound",
    "followupPlaceholder",
    "followupMoveUp",
    "followupMoveDown",
    "followupRemove",
    "followupAdd",
    "followupEmpty",
    "presetsSummary",
    "presetsIntro",
    "presetLine",
    "presetPhase",
    "presetPhasePlaceholder",
    "presetLabel",
    "presetLabelPlaceholder",
    "presetSuffix",
    "presetSuffixPlaceholder",
    "presetMoveUp",
    "presetMoveDown",
    "presetRemove",
    "presetAdd",
    "presetEmpty",
    "promptListCount",
)

IDS = {
    "followups": {
        "fold": "settingsFollowupsFold",
        "list": "feedbackFollowupsList",
        "empty": "settingsFollowupsEmpty",
        "add": "settingsFollowupsAdd",
        "count": "settingsFollowupsCount",
        "badge": "settingsFollowupsBadge",
        "intro": "settingsFollowupsIntro",
    },
    "presets": {
        "fold": "settingsPresetsFold",
        "list": "feedbackPresetsList",
        "empty": "settingsPresetsEmpty",
        "add": "settingsPresetsAdd",
        "count": "settingsPresetsCount",
        "badge": "settingsPresetsBadge",
        "intro": "settingsPresetsIntro",
    },
}
MODE_BOX = "feedbackResubmitMode"

# --------------------------------------------------------------------------------------------------
# Running the real scripts
# --------------------------------------------------------------------------------------------------


def _run_script(script: str) -> str:
    """Run a script in Node, handing it over on stdin: a command-line argument is capped at 128 KiB on Linux."""
    proc = subprocess.run(
        ["node", "-"],
        input=script,
        capture_output=True,
        check=False,
        text=True,
        timeout=30,
    )
    if proc.returncode != 0:
        raise AssertionError(
            f"node exited {proc.returncode}\nstdout={proc.stdout!r}\nstderr={proc.stderr!r}"
        )
    assert proc.stderr == "", proc.stderr
    return proc.stdout


def _result(stdout: str) -> Any:
    # Not splitlines(): it also cuts at U+0085, U+2028 and U+2029, which JSON.stringify leaves as they are.
    lines = [line for line in stdout.split("\n") if line.startswith("RESULT ")]
    assert len(lines) == 1, stdout
    return json.loads(lines[0][len("RESULT ") :])


def run_helpers(case_js: str) -> Any:
    """Run ``case_js`` with ``helpers`` = ``webview-helpers.js`` as Node loads it; the case calls ``out(value)`` once."""
    script = (
        f"const helpers = require({json.dumps(str(HELPERS_JS))});\n"
        "const out = (value) => { console.log('RESULT ' + JSON.stringify(value)); };\n"
        "const resolve = (value) => {\n"
        "  if (Array.isArray(value)) return value.map(resolve);\n"
        "  if (value && typeof value === 'object') {\n"
        "    if ('$repeat' in value) return value.$repeat[0].repeat(value.$repeat[1]);\n"
        "    if ('$concat' in value) return value.$concat.map(resolve).join('');\n"
        "    return Object.fromEntries(Object.entries(value).map(([k, v]) => [k, resolve(v)]));\n"
        "  }\n"
        "  return value;\n"
        "};\n" + case_js
    )
    return _result(_run_script(script))


PANEL_PRELUDE = r"""
const api = AIIAWebviewSettingsUi;
const panel = document.getElementById('settingsPanel');

// A stand-in for an element of the panel: children, attributes, listeners, focus.
let focusedNode = null;
class FakeNode {
  constructor(tag, namespace) {
    this.tagName = String(tag).toUpperCase();
    this.namespace = namespace || null;
    this.attributes = {};
    this.children = [];
    this.parentNode = null;
    this.listeners = {};
    this.className = '';
    this.value = '';
    this.textContent = '';
    this.hidden = false;
    this.disabled = false;
  }
  get firstChild() { return this.children[0] || null; }
  get nextSibling() {
    if (!this.parentNode) return null;
    const siblings = this.parentNode.children;
    return siblings[siblings.indexOf(this) + 1] || null;
  }
  setAttribute(name, value) { this.attributes[name] = String(value); }
  getAttribute(name) {
    return Object.prototype.hasOwnProperty.call(this.attributes, name) ? this.attributes[name] : null;
  }
  appendChild(child) {
    if (child.parentNode) child.parentNode.removeChild(child);
    child.parentNode = this;
    this.children.push(child);
    return child;
  }
  removeChild(child) {
    const index = this.children.indexOf(child);
    if (index < 0) throw new Error('removeChild: not a child');
    this.children.splice(index, 1);
    child.parentNode = null;
    return child;
  }
  insertBefore(child, reference) {
    if (child.parentNode) child.parentNode.removeChild(child);
    child.parentNode = this;
    const index = reference === null ? this.children.length : this.children.indexOf(reference);
    if (index < 0) throw new Error('insertBefore: reference is not a child');
    this.children.splice(index, 0, child);
    return child;
  }
  addEventListener(type, fn) { (this.listeners[type] = this.listeners[type] || []).push(fn); }
  dispatch(type) { for (const fn of this.listeners[type] || []) fn({ type, target: this }); }
  focus() { focusedNode = this; }
}

const NODE_IDS = {
  settingsFollowupsFold: 'details', feedbackFollowupsList: 'ol', settingsFollowupsEmpty: 'p',
  settingsFollowupsAdd: 'button', settingsFollowupsCount: 'span', settingsFollowupsBadge: 'span',
  settingsFollowupsIntro: 'p',
  settingsPresetsFold: 'details', feedbackPresetsList: 'ol', settingsPresetsEmpty: 'p',
  settingsPresetsAdd: 'button', settingsPresetsCount: 'span', settingsPresetsBadge: 'span',
  settingsPresetsIntro: 'p',
  feedbackResubmitMode: 'select', feedbackCountdown: 'input', feedbackResubmitPrompt: 'textarea',
  feedbackPromptSuffix: 'textarea', settingsConfigPath: 'input',
};
const nodes = {};
for (const [id, tag] of Object.entries(NODE_IDS)) {
  nodes[id] = new FakeNode(tag);
  nodes[id].id = id;
}
nodes.feedbackResubmitMode.value = 'escalate';
nodes.settingsFollowupsBadge.hidden = true;
nodes.settingsPresetsBadge.hidden = true;
const realGetElementById = document.getElementById.bind(document);
document.getElementById = (id) => (
  Object.prototype.hasOwnProperty.call(nodes, id) ? nodes[id] : realGetElementById(id)
);
document.createElement = (tag) => new FakeNode(tag);
document.createElementNS = (namespace, tag) => new FakeNode(tag, namespace);

// The text of a key: the key and its parameters, so that a test can tell what was asked for.
let language = '';
AIIA_I18N.t = (key, params) => language + key + (params
  ? '|' + Object.keys(params).map((name) => name + '=' + params[name]).join(',')
  : '');

// The server: what GET answers, and every request that was made.
const requests = [];
let serverConfig = {};
let serverMeta = {};
let getMode = 'ok';
let hold = false;
const held = [];
const reply = (payload, ok = true, status = 200) => ({ ok, status, json: async () => payload });
globalThis.fetch = (url, options) => {
  const body = options && options.body ? JSON.parse(options.body) : null;
  requests.push({ url: String(url), body });
  if (String(url).endsWith('/api/get-feedback-prompts')) {
    const answer = () => {
      if (getMode === 'network') throw new Error('network down');
      if (getMode === 'http_error') return reply({ status: 'success', config: {} }, false, 500);
      if (getMode === 'status_error') return reply({ status: 'error' });
      if (getMode === 'no_config') return reply({ status: 'success' });
      return reply({ status: 'success', config: serverConfig, meta: serverMeta });
    };
    if (hold) {
      return new Promise((resolve, reject) => {
        held.push((config) => {
          if (config !== undefined) serverConfig = config;
          try { resolve(answer()); } catch (error) { reject(error); }
        });
      });
    }
    try { return Promise.resolve(answer()); } catch (error) { return Promise.reject(error); }
  }
  return Promise.resolve(reply({ status: 'success' }));
};
const settle = async () => { for (let i = 0; i < 80; i += 1) await Promise.resolve(); };
const open = async (config) => {
  if (config !== undefined) serverConfig = config;
  await api.openSettings();
  await settle();
};
const answerHeld = async (config) => { held.shift()(config); await settle(); };

const updates = () => requests
  .filter((request) => request.url.endsWith('/api/update-feedback-config'))
  .map((request) => request.body);
const gets = () => requests.filter((request) => request.url.endsWith('/api/get-feedback-prompts')).length;
const queued = () => __timers.filter((timer) => timer.ms === 800 && !timer.cleared && !timer.ran).length;
const flushSave = async () => { __runNextTimer(800); await settle(); return updates(); };

const LIST_IDS = { followups: 'feedbackFollowupsList', presets: 'feedbackPresetsList' };
const ADD_IDS = { followups: 'settingsFollowupsAdd', presets: 'settingsPresetsAdd' };
const COUNT_IDS = { followups: 'settingsFollowupsCount', presets: 'settingsPresetsCount' };
const BADGE_IDS = { followups: 'settingsFollowupsBadge', presets: 'settingsPresetsBadge' };
const EMPTY_IDS = { followups: 'settingsFollowupsEmpty', presets: 'settingsPresetsEmpty' };
const listOf = (kind) => nodes[LIST_IDS[kind]];
const rowsOf = (kind) => listOf(kind).children;
const titleOf = (row) => row.children[0].children[0];
const buttonsOf = (row) => row.children[0].children[1].children;
const boxesOf = (row) => {
  const body = row.children[1];
  if (row.parentNode === nodes.feedbackFollowupsList) return { text: body.children[0].children[0] };
  return {
    phase: body.children[0].children[0].children[1],
    label: body.children[0].children[1].children[1],
    suffix: body.children[1].children[1],
  };
};
const addButton = (kind) => nodes[ADD_IDS[kind]];
const mode = nodes.feedbackResubmitMode;
const type = (box, value) => { box.value = value; box.dispatch('input'); };
const leave = (box, value) => { box.value = value; box.dispatch('change'); };
const valuesOf = (kind) => Array.from(rowsOf(kind)).map((row) => {
  const boxes = boxesOf(row);
  return kind === 'followups'
    ? boxes.text.value
    : { phase: boxes.phase.value, label: boxes.label.value, suffix: boxes.suffix.value };
});
const follow = (...sentences) => ({ resubmit_followups: sentences });
const out = (value) => process.stdout.write('RESULT ' + JSON.stringify(value) + '\n');
"""


def run_panel(
    case_js: str, *values: Any, helpers: bool = True, extra_ids: tuple[str, ...] = ()
) -> Any:
    """Run ``case_js`` against the real ``webview-settings-ui.js``; the case calls ``out(value)`` once.

    ``__JSON_0__``, ``__JSON_1__`` ... in ``case_js`` stand for ``values``, each written as JSON.
    """
    case_js = re.sub(
        r"__JSON_(\d+)__",
        lambda found: json.dumps(values[int(found.group(1))]),
        case_js,
    )
    script = _settings_harness(
        PANEL_PRELUDE + case_js, helpers=helpers, extra_ids=extra_ids
    )
    return _result(_run_script(script))


# --------------------------------------------------------------------------------------------------
# (A) The readers of the panel
# --------------------------------------------------------------------------------------------------


@needs_node
class TestTheReadersAgreeWithPython:
    def test_the_followups_agree_sample_by_sample(self) -> None:
        answer = run_helpers(
            f"""
            const samples = {json.dumps(FOLLOWUP_SAMPLES)}.map(resolve);
            out(samples.map((sample) => helpers.readResubmitFollowups(sample)));
            """
        )
        for sample, panel in zip(FOLLOWUP_SAMPLES, answer, strict=True):
            assert panel == prompt_switching.normalize_resubmit_followups(
                resolve(sample)
            ), repr(sample)[:60]

    def test_the_presets_agree_sample_by_sample(self) -> None:
        answer = run_helpers(
            f"""
            const samples = {json.dumps(PRESET_SAMPLES)}.map(resolve);
            out(samples.map((sample) => helpers.readSuffixPresets(sample)));
            """
        )
        for sample, panel in zip(PRESET_SAMPLES, answer, strict=True):
            assert panel == prompt_switching.normalize_suffix_presets(
                resolve(sample)
            ), repr(sample)[:60]

    def test_the_mode_agrees_sample_by_sample(self) -> None:
        answer = run_helpers(
            f"""
            const samples = {json.dumps(MODE_SAMPLES)};
            out(samples.map((sample) => helpers.readResubmitMode(sample)));
            """
        )
        for sample, panel in zip(MODE_SAMPLES, answer, strict=True):
            assert panel == prompt_switching.normalize_resubmit_mode(sample), repr(
                sample
            )

    def test_the_white_space_is_the_white_space_of_python_for_every_code_point(
        self,
    ) -> None:
        answer = run_helpers(
            """
            const blank = [];
            const trimmed = [];
            const modes = [];
            for (let code = 0; code < 0x10000; code += 1) {
              const character = String.fromCharCode(code);
              if (helpers.readResubmitFollowups([character]).length === 0) blank.push(code);
              const phase = helpers.readSuffixPresets([{ phase: character + 'x' }]);
              trimmed.push(phase.length ? phase[0].phase.length : -1);
              modes.push(helpers.readResubmitMode(character + 'rotate'));
            }
            out({ blank, trimmed, modes });
            """
        )
        blank = [
            code
            for code in range(0x10000)
            if not prompt_switching.normalize_resubmit_followups([chr(code)])
        ]
        assert answer["blank"] == blank
        assert 0x20 in blank and 0xA0 in blank and 0x3000 in blank
        assert 0xFEFF not in blank and 0x200B not in blank
        trimmed = []
        for code in range(0x10000):
            kept = prompt_switching.normalize_suffix_presets(
                [{"phase": chr(code) + "x"}]
            )
            trimmed.append(len(kept[0]["phase"]) if kept else -1)
        assert answer["trimmed"] == trimmed
        assert answer["modes"] == [
            prompt_switching.normalize_resubmit_mode(chr(code) + "rotate")
            for code in range(0x10000)
        ]

    def test_a_limit_counts_code_points_and_not_utf16_units(self) -> None:
        answer = run_helpers(
            f"""
            const sentence = '😀'.repeat({prompt_switching.PROMPT_TEXT_MAX_LENGTH + 3});
            const phase = '😀'.repeat({task_constants.LOOP_LABEL_MAX_LENGTH + 3});
            const label = '😀'.repeat({task_constants.HEADER_LABEL_MAX_LENGTH + 3});
            const followups = helpers.readResubmitFollowups([sentence]);
            const presets = helpers.readSuffixPresets([{{ phase, label, suffix: sentence }}]);
            out({{
              sentence: Array.from(followups[0]).length,
              phase: Array.from(presets[0].phase).length,
              label: Array.from(presets[0].label).length,
              suffix: Array.from(presets[0].suffix).length,
              condition: [
                Array.from(helpers.readPresetCondition(phase, helpers.PRESET_PHASE_MAX)).length,
                Array.from(helpers.readPresetCondition(label, helpers.PRESET_LABEL_MAX)).length,
              ],
              broken: [followups[0], presets[0].phase, presets[0].label, presets[0].suffix]
                .some((text) => /[\\ud800-\\udbff](?![\\udc00-\\udfff])|(?<![\\ud800-\\udbff])[\\udc00-\\udfff]/.test(text)),
            }});
            """
        )
        assert answer == {
            "sentence": prompt_switching.PROMPT_TEXT_MAX_LENGTH,
            "phase": task_constants.LOOP_LABEL_MAX_LENGTH,
            "label": task_constants.HEADER_LABEL_MAX_LENGTH,
            "suffix": prompt_switching.PROMPT_TEXT_MAX_LENGTH,
            "condition": [
                task_constants.LOOP_LABEL_MAX_LENGTH,
                task_constants.HEADER_LABEL_MAX_LENGTH,
            ],
            "broken": False,
        }

    def test_the_limits_of_the_panel_are_the_limits_of_the_server(self) -> None:
        answer = run_helpers(
            """
            out({
              modes: helpers.RESUBMIT_MODES,
              followups: helpers.RESUBMIT_FOLLOWUPS_MAX,
              presets: helpers.SUFFIX_PRESETS_MAX,
              text: helpers.PROMPT_TEXT_MAX,
              phase: helpers.PRESET_PHASE_MAX,
              label: helpers.PRESET_LABEL_MAX,
            });
            """
        )
        assert answer == {
            "modes": list(prompt_switching.RESUBMIT_MODES),
            "followups": prompt_switching.RESUBMIT_FOLLOWUPS_MAX,
            "presets": prompt_switching.SUFFIX_PRESETS_MAX,
            "text": prompt_switching.PROMPT_TEXT_MAX_LENGTH,
            "phase": task_constants.LOOP_LABEL_MAX_LENGTH,
            "label": task_constants.HEADER_LABEL_MAX_LENGTH,
        }

    def test_the_table_of_the_two_lists_is_the_one_the_script_needs(self) -> None:
        answer = run_helpers(
            """
            out(Object.fromEntries(Object.entries(helpers.PROMPT_LISTS).map(([kind, spec]) => [
              kind, { key: spec.key, max: spec.max, first: spec.first, read: typeof spec.read },
            ])));
            """
        )
        assert answer == {
            "followups": {
                "key": "resubmit_followups",
                "max": prompt_switching.RESUBMIT_FOLLOWUPS_MAX,
                "first": 2,
                "read": "function",
            },
            "presets": {
                "key": "prompt_suffix_presets",
                "max": prompt_switching.SUFFIX_PRESETS_MAX,
                "first": 1,
                "read": "function",
            },
        }

    def test_the_readers_of_the_table_are_the_readers_of_the_module(self) -> None:
        answer = run_helpers(
            """
            const sentences = ['a', ' ', 5, 'b '];
            const lines = [{ phase: ' p ', suffix: 's' }, {}, 3];
            out({
              followups: helpers.PROMPT_LISTS.followups.read(sentences),
              presets: helpers.PROMPT_LISTS.presets.read(lines),
              sameFollowups: JSON.stringify(helpers.PROMPT_LISTS.followups.read(sentences))
                === JSON.stringify(helpers.readResubmitFollowups(sentences)),
              samePresets: JSON.stringify(helpers.PROMPT_LISTS.presets.read(lines))
                === JSON.stringify(helpers.readSuffixPresets(lines)),
            });
            """
        )
        assert answer["followups"] == ["a", "b "]
        assert answer["presets"] == [{"phase": "p", "label": "", "suffix": "s"}]
        assert answer["sameFollowups"] and answer["samePresets"]

    def test_what_the_panel_reads_is_never_refused_by_the_server(self) -> None:
        answer = run_helpers(
            f"""
            out({{
              followups: {json.dumps(FOLLOWUP_SAMPLES)}.map(resolve).map((s) => helpers.readResubmitFollowups(s)),
              presets: {json.dumps(PRESET_SAMPLES)}.map(resolve).map((s) => helpers.readSuffixPresets(s)),
              modes: {json.dumps(MODE_SAMPLES)}.map((s) => helpers.readResubmitMode(s)),
            }});
            """
        )
        for value in answer["followups"]:
            assert prompt_switching.unusable_fields({"resubmit_followups": value}) == []
        for value in answer["presets"]:
            assert (
                prompt_switching.unusable_fields({"prompt_suffix_presets": value}) == []
            )
        for value in answer["modes"]:
            assert prompt_switching.unusable_fields({"resubmit_mode": value}) == []

    def test_a_reader_leaves_what_it_has_read_as_it_is(self) -> None:
        answer = run_helpers(
            f"""
            const followups = {json.dumps(FOLLOWUP_SAMPLES)}.map(resolve).map((s) => helpers.readResubmitFollowups(s));
            const presets = {json.dumps(PRESET_SAMPLES)}.map(resolve).map((s) => helpers.readSuffixPresets(s));
            out({{
              followups: followups.map((v) => JSON.stringify(helpers.readResubmitFollowups(v)) === JSON.stringify(v)),
              presets: presets.map((v) => JSON.stringify(helpers.readSuffixPresets(v)) === JSON.stringify(v)),
            }});
            """
        )
        assert all(answer["followups"]) and all(answer["presets"])

    def test_the_readers_do_not_change_what_they_were_given(self) -> None:
        answer = run_helpers(
            """
            const followups = ['  a  ', '', 'b'];
            const presets = [{ phase: ' p ', label: '', suffix: ' s ' }, {}];
            const before = JSON.stringify([followups, presets]);
            helpers.readResubmitFollowups(followups);
            helpers.readSuffixPresets(presets);
            out(JSON.stringify([followups, presets]) === before);
            """
        )
        assert answer is True

    def test_the_panel_and_the_page_answer_alike_for_every_sample(self) -> None:
        panel = run_helpers(
            f"""
            out({{
              followups: {json.dumps(FOLLOWUP_SAMPLES)}.map(resolve).map((s) => helpers.readResubmitFollowups(s)),
              presets: {json.dumps(PRESET_SAMPLES)}.map(resolve).map((s) => helpers.readSuffixPresets(s)),
              modes: {json.dumps(MODE_SAMPLES)}.map((s) => helpers.readResubmitMode(s)),
            }});
            """
        )
        page = run_page(
            f"""
            out({{
              followups: {json.dumps(FOLLOWUP_SAMPLES)}.map(resolve).map((s) => exported._promptFollowups(s)),
              presets: {json.dumps(PRESET_SAMPLES)}.map(resolve).map((s) => exported._promptPresets(s)),
              modes: {json.dumps(MODE_SAMPLES)}.map((s) => exported._promptMode(s)),
            }});
            """
        )
        assert panel == page


# --------------------------------------------------------------------------------------------------
# (B) The script of the panel
# --------------------------------------------------------------------------------------------------

LOADED = {
    "resubmit_followups": ["a", "  ", 5, "b"],
    "resubmit_mode": " Rotate ",
    "prompt_suffix_presets": [{"phase": " p ", "label": "", "suffix": "s"}, {}, 3],
}


@needs_node
class TestLoading:
    def test_the_three_settings_are_read_through_the_readers(self) -> None:
        shown = run_panel(
            """
            await open(__JSON_0__);
            out({
              followups: valuesOf('followups'), presets: valuesOf('presets'), mode: mode.value,
              asked: requests.map((request) => request.url),
            });
            """,
            LOADED,
        )
        assert shown["followups"] == ["a", "b"]
        assert shown["presets"] == [{"phase": "p", "label": "", "suffix": "s"}]
        assert shown["mode"] == "rotate"
        assert shown["asked"][-1].endswith("/api/get-feedback-prompts")

    def test_an_old_server_gives_the_defaults_and_opens_the_editor(self) -> None:
        shown = run_panel(
            """
            await open({ frontend_countdown: 60, resubmit_prompt: 'P', prompt_suffix: 'S' });
            out({
              followups: rowsOf('followups').length, presets: rowsOf('presets').length, mode: mode.value,
              add: [addButton('followups').disabled, addButton('presets').disabled],
              modeDisabled: mode.disabled,
              countdown: nodes.feedbackCountdown.value, prompt: nodes.feedbackResubmitPrompt.value,
              suffix: nodes.feedbackPromptSuffix.value,
            });
            """
        )
        assert shown == {
            "followups": 0,
            "presets": 0,
            "mode": "escalate",
            "add": [False, False],
            "modeDisabled": False,
            "countdown": "60",
            "prompt": "P",
            "suffix": "S",
        }

    @pytest.mark.parametrize(
        "get_mode", ["network", "http_error", "status_error", "no_config"]
    )
    def test_a_server_that_does_not_answer_leaves_the_editor_closed(
        self, get_mode: str
    ) -> None:
        shown = run_panel(
            """
            getMode = __JSON_0__;
            await open({ ...follow('kept?') });
            out({
              followups: rowsOf('followups').length, presets: rowsOf('presets').length,
              add: [addButton('followups').disabled, addButton('presets').disabled],
              modeDisabled: mode.disabled, updates: updates().length,
            });
            """,
            get_mode,
        )
        assert shown == {
            "followups": 0,
            "presets": 0,
            "add": [True, True],
            "modeDisabled": True,
            "updates": 0,
        }

    def test_the_editor_is_closed_until_the_first_answer(self) -> None:
        shown = run_panel(
            """
            hold = true;
            serverConfig = { ...follow('a') };
            await api.openSettings();
            await settle();
            const waiting = {
              add: [addButton('followups').disabled, addButton('presets').disabled],
              modeDisabled: mode.disabled, rows: rowsOf('followups').length,
            };
            await answerHeld();
            out({
              waiting,
              answered: {
                add: [addButton('followups').disabled, addButton('presets').disabled],
                modeDisabled: mode.disabled, rows: rowsOf('followups').length,
              },
            });
            """
        )
        assert shown["waiting"] == {
            "add": [True, True],
            "modeDisabled": True,
            "rows": 0,
        }
        assert shown["answered"] == {
            "add": [False, False],
            "modeDisabled": False,
            "rows": 1,
        }

    def test_a_press_on_add_before_the_first_answer_adds_nothing(self) -> None:
        # A disabled button cannot be pressed, but a row added to a list that was never read would replace the
        # server's list at the next save, so the script holds the line on its own.
        shown = run_panel(
            """
            hold = true;
            serverConfig = { ...follow('a', 'b') };
            await api.openSettings();
            await settle();
            addButton('followups').dispatch('click');
            addButton('presets').dispatch('click');
            const during = { followups: rowsOf('followups').length, presets: rowsOf('presets').length };
            await answerHeld();
            out({ during, after: valuesOf('followups'), queued: queued(), updates: updates().length });
            """
        )
        assert shown == {
            "during": {"followups": 0, "presets": 0},
            "after": ["a", "b"],
            "queued": 0,
            "updates": 0,
        }

    def test_a_second_answer_replaces_the_rows(self) -> None:
        shown = run_panel(
            """
            await open(follow('a', 'b'));
            const first = valuesOf('followups');
            await open(follow('c'));
            out({ first, second: valuesOf('followups'), gets: gets() });
            """
        )
        assert shown == {"first": ["a", "b"], "second": ["c"], "gets": 2}

    def test_an_edit_of_another_box_while_waiting_does_not_stop_the_lists(
        self,
    ) -> None:
        shown = run_panel(
            """
            hold = true;
            serverConfig = {
              ...follow('a', 'b'), resubmit_prompt: 'from the server', resubmit_mode: 'rotate',
            };
            await api.openSettings();
            await settle();
            type(nodes.feedbackResubmitPrompt, 'typed meanwhile');
            await answerHeld();
            out({
              followups: valuesOf('followups'), mode: mode.value,
              prompt: nodes.feedbackResubmitPrompt.value,
              add: addButton('followups').disabled,
            });
            """
        )
        assert shown == {
            "followups": ["a", "b"],
            "mode": "rotate",
            "prompt": "typed meanwhile",
            "add": False,
        }

    def test_an_edit_of_a_list_while_waiting_is_not_drawn_over(self) -> None:
        shown = run_panel(
            """
            await open(follow('a', 'b'));
            hold = true;
            await api.openSettings();
            await settle();
            type(boxesOf(rowsOf('followups')[0]).text, 'mine');
            await answerHeld(follow('x', 'y', 'z'));
            out({ followups: valuesOf('followups'), mode: mode.value });
            """
        )
        assert shown == {"followups": ["mine", "b"], "mode": "escalate"}

    def test_a_change_of_the_mode_while_waiting_is_not_drawn_over(self) -> None:
        shown = run_panel(
            """
            await open({ ...follow('a'), resubmit_mode: 'escalate' });
            hold = true;
            await api.openSettings();
            await settle();
            leave(mode, 'rotate');
            await answerHeld({ ...follow('x', 'y'), resubmit_mode: 'escalate' });
            out({ followups: valuesOf('followups'), mode: mode.value });
            """
        )
        assert shown == {"followups": ["a"], "mode": "rotate"}

    def test_a_page_without_the_mode_select_still_draws_the_lists(self) -> None:
        shown = run_panel(
            """
            delete nodes.feedbackResubmitMode;
            await open({ ...follow('a', 'b'), resubmit_mode: 'rotate' });
            addButton('followups').dispatch('click');
            out({ followups: valuesOf('followups'), add: addButton('followups').disabled });
            """
        )
        assert shown == {"followups": ["a", "b", ""], "add": False}

    def test_an_answer_without_a_config_changes_nothing(self) -> None:
        shown = run_panel(
            """
            await open(follow('a'));
            getMode = 'no_config';
            await open();
            out({ followups: valuesOf('followups'), mode: mode.value, add: addButton('followups').disabled });
            """
        )
        assert shown == {"followups": ["a"], "mode": "escalate", "add": False}

    def test_loading_does_not_save_anything(self) -> None:
        shown = run_panel(
            """
            await open({ ...follow('a'), resubmit_mode: 'rotate' });
            out({ updates: updates().length, queued: queued() });
            """
        )
        assert shown == {"updates": 0, "queued": 0}


@needs_node
class TestDrawingTheRows:
    def test_the_followups_are_drawn_with_their_titles_and_buttons(self) -> None:
        shown = run_panel(
            """
            await open(follow('A', 'B', 'C'));
            const rows = Array.from(rowsOf('followups'));
            out(rows.map((row) => ({
              tag: row.tagName, cls: row.className,
              title: titleOf(row).textContent,
              text: boxesOf(row).text.value,
              label: boxesOf(row).text.getAttribute('aria-label'),
              placeholder: boxesOf(row).text.getAttribute('placeholder'),
              buttons: buttonsOf(row).map((b) => [
                b.getAttribute('data-action'), b.getAttribute('aria-label'),
                b.getAttribute('title'), b.getAttribute('aria-disabled')]),
            })));
            """
        )
        assert [row["text"] for row in shown] == ["A", "B", "C"]
        assert {row["tag"] for row in shown} == {"LI"}
        assert {row["cls"] for row in shown} == {"settings-prompt-row"}
        # the resubmit prompt is round 1: the first sentence is round 2
        assert [row["title"] for row in shown] == [
            "settings.feedback.followupRound|number=2",
            "settings.feedback.followupRound|number=3",
            "settings.feedback.followupRound|number=4",
        ]
        assert [row["label"] for row in shown] == [row["title"] for row in shown]
        assert {row["placeholder"] for row in shown} == {
            "settings.feedback.followupPlaceholder"
        }
        for index, row in enumerate(shown):
            number = index + 2
            assert row["buttons"] == [
                [
                    "up",
                    f"settings.feedback.followupMoveUp|number={number}",
                    f"settings.feedback.followupMoveUp|number={number}",
                    "true" if index == 0 else "false",
                ],
                [
                    "down",
                    f"settings.feedback.followupMoveDown|number={number}",
                    f"settings.feedback.followupMoveDown|number={number}",
                    "true" if index == 2 else "false",
                ],
                [
                    "remove",
                    f"settings.feedback.followupRemove|number={number}",
                    f"settings.feedback.followupRemove|number={number}",
                    None,
                ],
            ]

    def test_the_lines_are_drawn_with_their_titles_captions_and_boxes(self) -> None:
        shown = run_panel(
            """
            await open({ prompt_suffix_presets: __JSON_0__ });
            const rows = Array.from(rowsOf('presets'));
            out(rows.map((row) => {
              const boxes = boxesOf(row);
              return {
                title: titleOf(row).textContent,
                group: row.children[1].getAttribute('aria-label'),
                role: row.children[1].getAttribute('role'),
                values: [boxes.phase.value, boxes.label.value, boxes.suffix.value],
                tags: [boxes.phase.tagName, boxes.label.tagName, boxes.suffix.tagName],
                captions: [
                  row.children[1].children[0].children[0].children[0].textContent,
                  row.children[1].children[0].children[1].children[0].textContent,
                  row.children[1].children[1].children[0].textContent,
                ],
                placeholders: [boxes.phase, boxes.label, boxes.suffix].map((b) => b.getAttribute('placeholder')),
              };
            }));
            """,
            PAGE_PRESETS,
        )
        assert [row["values"] for row in shown] == [
            [item["phase"], item["label"], item["suffix"]] for item in PAGE_PRESETS
        ]
        # a line is line 1, 2, 3 (there is no round 1 to count first)
        assert [row["title"] for row in shown] == [
            "settings.feedback.presetLine|number=1",
            "settings.feedback.presetLine|number=2",
            "settings.feedback.presetLine|number=3",
        ]
        for row in shown:
            assert row["group"] == row["title"]
            assert row["role"] == "group"
            assert row["tags"] == ["INPUT", "INPUT", "TEXTAREA"]
            assert row["captions"] == [
                "settings.feedback.presetPhase",
                "settings.feedback.presetLabel",
                "settings.feedback.presetSuffix",
            ]
            assert row["placeholders"] == [
                "settings.feedback.presetPhasePlaceholder",
                "settings.feedback.presetLabelPlaceholder",
                "settings.feedback.presetSuffixPlaceholder",
            ]

    def test_the_buttons_of_the_lines_use_the_keys_of_the_lines(self) -> None:
        shown = run_panel(
            """
            await open({ prompt_suffix_presets: __JSON_0__ });
            out(Array.from(rowsOf('presets')).map((row) =>
              buttonsOf(row).map((b) => [b.getAttribute('aria-label'), b.getAttribute('title')])));
            """,
            PAGE_PRESETS[:2],
        )
        assert shown == [
            [
                [
                    f"settings.feedback.preset{name}|number={number}",
                    f"settings.feedback.preset{name}|number={number}",
                ]
                for name in ("MoveUp", "MoveDown", "Remove")
            ]
            for number in (1, 2)
        ]

    def test_a_single_row_can_neither_move_up_nor_down(self) -> None:
        states = run_panel(
            """
            await open(follow('only'));
            const [up, down, remove] = buttonsOf(rowsOf('followups')[0]);
            out([up, down, remove].map((b) => b.getAttribute('aria-disabled')));
            """
        )
        assert states == ["true", "true", None]

    def test_the_two_ends_are_marked_and_the_middle_is_not(self) -> None:
        states = run_panel(
            """
            await open(follow('a', 'b', 'c', 'd'));
            out(Array.from(rowsOf('followups')).map((row) => [
              buttonsOf(row)[0].getAttribute('aria-disabled'),
              buttonsOf(row)[1].getAttribute('aria-disabled')]));
            """
        )
        assert states == [
            ["true", "false"],
            ["false", "false"],
            ["false", "false"],
            ["false", "true"],
        ]

    def test_the_counts_the_badges_and_the_empty_notes_follow_the_rows(self) -> None:
        shown = run_panel(
            """
            await open({ ...follow('a', 'b'), prompt_suffix_presets: [] });
            out({
              count: [nodes.settingsFollowupsCount.textContent, nodes.settingsPresetsCount.textContent],
              badge: [nodes.settingsFollowupsBadge.textContent, nodes.settingsFollowupsBadge.hidden,
                      nodes.settingsPresetsBadge.hidden],
              empty: [nodes.settingsFollowupsEmpty.hidden, nodes.settingsPresetsEmpty.hidden],
              add: [addButton('followups').disabled, addButton('presets').disabled],
            });
            """
        )
        assert shown == {
            "count": [
                "settings.feedback.promptListCount|count=2,max=20",
                "settings.feedback.promptListCount|count=0,max=20",
            ],
            "badge": ["2", False, True],
            "empty": [True, False],
            "add": [False, False],
        }

    def test_the_lines_have_a_count_and_a_badge_of_their_own(self) -> None:
        shown = run_panel(
            """
            await open({ prompt_suffix_presets: [__JSON_0__, __JSON_0__, __JSON_0__] });
            out({
              count: [nodes.settingsFollowupsCount.textContent, nodes.settingsPresetsCount.textContent],
              badge: [nodes.settingsFollowupsBadge.hidden, nodes.settingsPresetsBadge.hidden,
                      nodes.settingsPresetsBadge.textContent],
              empty: [nodes.settingsFollowupsEmpty.hidden, nodes.settingsPresetsEmpty.hidden],
              add: [addButton('followups').disabled, addButton('presets').disabled],
            });
            """,
            PAGE_PRESETS[0],
        )
        assert shown == {
            "count": [
                "settings.feedback.promptListCount|count=0,max=20",
                "settings.feedback.promptListCount|count=3,max=20",
            ],
            "badge": [True, False, "3"],
            "empty": [False, True],
            "add": [False, False],
        }

    def test_the_folds_start_as_an_empty_closed_editor(self) -> None:
        # Before the first answer: no row, the note, a count of zero, a badge nobody sees, a button that waits.
        shown = run_panel(
            """
            await api.openSettings();
            out({
              count: [nodes.settingsFollowupsCount.textContent, nodes.settingsPresetsCount.textContent],
              badge: [nodes.settingsFollowupsBadge.hidden, nodes.settingsPresetsBadge.hidden],
              empty: [nodes.settingsFollowupsEmpty.hidden, nodes.settingsPresetsEmpty.hidden],
              add: [addButton('followups').disabled, addButton('presets').disabled],
              folds: [nodes.settingsFollowupsFold.hidden, nodes.settingsPresetsFold.hidden],
            });
            """
        )
        assert shown == {
            "count": [
                "settings.feedback.promptListCount|count=0,max=20",
                "settings.feedback.promptListCount|count=0,max=20",
            ],
            "badge": [True, True],
            "empty": [False, False],
            "add": [True, True],
            "folds": [False, False],
        }

    def test_the_add_button_is_off_when_the_list_is_full(self) -> None:
        shown = run_panel(
            """
            const full = Array.from({ length: 20 }, (_, n) => 's' + n);
            await open(follow(...full));
            out({ rows: rowsOf('followups').length, add: addButton('followups').disabled,
                  badge: nodes.settingsFollowupsBadge.textContent,
                  count: nodes.settingsFollowupsCount.textContent });
            """
        )
        assert shown == {
            "rows": 20,
            "add": True,
            "badge": "20",
            "count": "settings.feedback.promptListCount|count=20,max=20",
        }

    def test_the_mode_select_shows_the_mode(self) -> None:
        shown = run_panel(
            """
            await open({ resubmit_mode: ' ROTATE ' });
            const first = mode.value;
            await open({ resubmit_mode: 'bogus' });
            out([first, mode.value]);
            """
        )
        assert shown == ["rotate", "escalate"]

    def test_the_badge_is_there_from_the_first_row_on(self) -> None:
        seen = run_panel(
            """
            const badge = nodes.settingsFollowupsBadge;
            await open({});
            const seen = [[badge.hidden, badge.textContent]];
            for (const config of [follow('a'), follow('a', 'b'), {}]) {
              await open(config);
              seen.push([badge.hidden, badge.textContent]);
            }
            out(seen);
            """
        )
        assert seen == [[True, "0"], [False, "1"], [False, "2"], [True, "0"]]

    def test_the_arrows_point_the_way_the_buttons_say_and_the_cross_is_a_cross(
        self,
    ) -> None:
        icons = run_panel(
            """
            await open(follow('a'));
            const [up, down, remove] = buttonsOf(rowsOf('followups')[0]);
            const shapes = (button) => button.children[0].children.map(
              (shape) => ({ tag: shape.tagName, ...shape.attributes }));
            out({ up: shapes(up), down: shapes(down), remove: shapes(remove),
                  box: up.children[0].attributes.viewBox, svg: up.children[0].attributes });
            """
        )
        assert icons["box"] == "0 0 24 24"
        # drawn with the colour of the text, as a line, or the button shows nothing
        svg = icons["svg"]
        assert (svg["fill"], svg["stroke"]) == ("none", "currentColor")
        assert float(svg["stroke-width"]) > 0
        assert (svg["stroke-linecap"], svg["stroke-linejoin"]) == ("round", "round")

        def corners(shape: dict[str, str]) -> list[tuple[int, int]]:
            numbers = [int(number) for number in shape["points"].split()]
            return list(zip(numbers[0::2], numbers[1::2], strict=True))

        for name, higher in (("up", True), ("down", False)):
            (shape,) = icons[name]
            assert shape["tag"] == "POLYLINE", name
            first, middle, last = corners(shape)
            assert first[1] == last[1], "the two ends are level"
            assert (
                first[0] != last[0]
                and sorted([first[0], middle[0], last[0]])[1] == middle[0]
            )
            # y grows downwards: the tip of an arrow that points up is the highest point
            assert (middle[1] < first[1]) is higher, name
            assert all(
                0 <= value <= 24 for point in (first, middle, last) for value in point
            )

        lines = icons["remove"]
        assert [line["tag"] for line in lines] == ["LINE", "LINE"]
        ends = [
            {(int(line["x1"]), int(line["y1"])), (int(line["x2"]), int(line["y2"]))}
            for line in lines
        ]
        assert ends[0] != ends[1], "two different lines"
        points = ends[0] | ends[1]
        assert len(points) == 4, "four corners"
        assert len({x for x, _ in points}) == 2 and len({y for _, y in points}) == 2, (
            "the corners of a square"
        )
        for end in ends:
            assert len({x for x, _ in end}) == 2 and len({y for _, y in end}) == 2, (
                "each line is a diagonal"
            )
        assert all(0 <= value <= 24 for x, y in points for value in (x, y))

    def test_drawing_again_replaces_the_rows_and_does_not_add_to_them(self) -> None:
        shown = run_panel(
            """
            await open(follow('a', 'b'));
            await open();
            await open();
            out({ values: valuesOf('followups'), children: rowsOf('followups').length });
            """
        )
        assert shown == {"values": ["a", "b"], "children": 2}

    def test_a_row_the_person_left_empty_is_not_drawn_again(self) -> None:
        shown = run_panel(
            """
            await open(follow('a'));
            addButton('followups').dispatch('click');
            const withBlank = rowsOf('followups').length;
            await open();
            out([withBlank, rowsOf('followups').length]);
            """
        )
        assert shown == [2, 1]

    def test_a_row_has_the_shape_the_style_and_a_reader_of_the_screen_expect(
        self,
    ) -> None:
        shape = run_panel(
            """
            await open({ ...follow('a'), prompt_suffix_presets: [{ phase: 'p', label: 'l', suffix: 's' }] });
            const describe = (node) => ({
              tag: node.tagName, cls: node.className,
              children: node.children.map(describe),
              attributes: node.attributes,
            });
            out({ followup: describe(rowsOf('followups')[0]), preset: describe(rowsOf('presets')[0]) });
            """
        )
        row = shape["followup"]
        assert (row["tag"], row["cls"]) == ("LI", "settings-prompt-row")
        head, boxes = row["children"]
        assert (head["tag"], head["cls"]) == ("DIV", "settings-prompt-row-head")
        title, actions = head["children"]
        assert (title["tag"], title["cls"]) == ("SPAN", "settings-prompt-row-title")
        assert (actions["tag"], actions["cls"]) == (
            "DIV",
            "settings-prompt-row-actions",
        )
        assert [
            button["attributes"]["data-action"] for button in actions["children"]
        ] == ["up", "down", "remove"]
        for button in actions["children"]:
            assert button["tag"] == "BUTTON"
            assert button["cls"] == "settings-prompt-btn"
            assert button["attributes"]["type"] == "button", "never a submit button"
            (icon,) = button["children"]
            assert icon["tag"] == "SVG"
            assert icon["attributes"]["aria-hidden"] == "true"
            assert icon["attributes"]["focusable"] == "false"
            assert icon["attributes"]["class"] == "settings-prompt-icon"
            assert icon["children"], "the icon is drawn"
        assert (boxes["tag"], boxes["cls"]) == ("DIV", "settings-prompt-row-boxes")
        (wrapper,) = boxes["children"]
        assert (wrapper["tag"], wrapper["cls"]) == ("DIV", "settings-field")
        (sentence,) = wrapper["children"]
        assert sentence["tag"] == "TEXTAREA"

        line = shape["preset"]
        _, group = line["children"]
        assert group["attributes"]["role"] == "group"
        conditions, suffix = group["children"]
        assert conditions["cls"] == "settings-prompt-conditions"
        for field, tag in zip(conditions["children"], ("INPUT", "INPUT"), strict=True):
            assert (field["tag"], field["cls"]) == ("LABEL", "settings-field")
            caption, box = field["children"]
            assert (caption["tag"], caption["cls"]) == ("SPAN", "settings-label")
            assert box["tag"] == tag
        assert (suffix["tag"], suffix["cls"]) == ("LABEL", "settings-field")
        assert [child["tag"] for child in suffix["children"]] == ["SPAN", "TEXTAREA"]

    def test_no_text_of_the_server_is_ever_taken_for_markup(self) -> None:
        # The sentences are the person's own words and may hold anything; they go into boxes as values, and
        # the titles and captions are set as text.  No node is given a property that parses markup.
        shown = run_panel(
            """
            const hostile = '<img src=x onerror=alert(1)></li><script>alert(2)</script>';
            await open({ ...follow(hostile), prompt_suffix_presets: [{ phase: hostile, label: hostile, suffix: hostile }] });
            const seen = [];
            const walk = (node) => {
              for (const name of ['innerHTML', 'outerHTML', 'insertAdjacentHTML']) {
                if (Object.prototype.hasOwnProperty.call(node, name)) seen.push(name);
              }
              node.children.forEach(walk);
            };
            walk(listOf('followups'));
            walk(listOf('presets'));
            out({
              seen, text: boxesOf(rowsOf('followups')[0]).text.value === hostile,
              kids: [rowsOf('followups').length, rowsOf('presets').length],
            });
            """
        )
        assert shown == {"seen": [], "text": True, "kids": [1, 1]}


@needs_node
class TestTheBoxes:
    def test_the_followup_box_has_the_limit_the_size_and_a_description(self) -> None:
        attributes = run_panel(
            """
            await open(follow('a'));
            out(boxesOf(rowsOf('followups')[0]).text.attributes);
            """
        )
        assert attributes["maxlength"] == str(prompt_switching.PROMPT_TEXT_MAX_LENGTH)
        assert attributes["rows"] == "2"
        assert attributes["aria-describedby"] == "settingsFollowupsIntro"
        assert "type" not in attributes

    def test_the_line_boxes_have_the_limits_of_the_task_side(self) -> None:
        attributes = run_panel(
            """
            await open({ prompt_suffix_presets: [{ phase: 'p', label: 'l', suffix: 's' }] });
            const boxes = boxesOf(rowsOf('presets')[0]);
            out({ phase: boxes.phase.attributes, label: boxes.label.attributes, suffix: boxes.suffix.attributes });
            """
        )
        assert attributes["phase"]["maxlength"] == str(
            task_constants.LOOP_LABEL_MAX_LENGTH
        )
        assert attributes["label"]["maxlength"] == str(
            task_constants.HEADER_LABEL_MAX_LENGTH
        )
        assert attributes["suffix"]["maxlength"] == str(
            prompt_switching.PROMPT_TEXT_MAX_LENGTH
        )
        assert attributes["suffix"]["rows"] == "2"
        for name in ("phase", "label", "suffix"):
            assert attributes[name]["aria-describedby"] == "settingsPresetsIntro"
        for name in ("phase", "label"):
            assert attributes[name]["type"] == "text"
            assert attributes[name]["autocomplete"] == "off"
            assert attributes[name]["autocapitalize"] == "off"
            assert attributes[name]["autocorrect"] == "off"
            assert attributes[name]["spellcheck"] == "false"

    def test_every_box_keeps_the_text_exactly_as_it_was_given(self) -> None:
        values = run_panel(
            """
            const text = '\\n  keep my spaces  \\n';
            await open({ ...follow(text), prompt_suffix_presets: [{ phase: ' p ', label: 'l', suffix: text }] });
            out({ followup: valuesOf('followups')[0], line: valuesOf('presets')[0] });
            """
        )
        assert values["followup"] == "\n  keep my spaces  \n"
        # the conditions are stored without their outer white space; the suffix is not
        assert values["line"] == {
            "phase": "p",
            "label": "l",
            "suffix": "\n  keep my spaces  \n",
        }


@needs_node
class TestEditing:
    def test_typing_a_sentence_queues_the_list_as_the_server_will_keep_it(
        self,
    ) -> None:
        shown = run_panel(
            """
            await open(follow('a', 'b', 'c'));
            type(boxesOf(rowsOf('followups')[1]).text, '   ');
            out({ saved: await flushSave(), rows: valuesOf('followups') });
            """
        )
        # the blank sentence is not sent; the box still holds what was typed
        assert shown["saved"] == [{"resubmit_followups": ["a", "c"]}]
        assert shown["rows"] == ["a", "   ", "c"]

    def test_a_sentence_is_sent_as_typed_with_its_line_breaks(self) -> None:
        shown = run_panel(
            """
            await open(follow('a'));
            type(boxesOf(rowsOf('followups')[0]).text, '\\n  Please look again.  \\n');
            out(await flushSave());
            """
        )
        assert shown == [{"resubmit_followups": ["\n  Please look again.  \n"]}]

    def test_typing_in_a_line_queues_the_lines_as_the_server_will_keep_them(
        self,
    ) -> None:
        shown = run_panel(
            """
            await open({ prompt_suffix_presets: [__JSON_0__, __JSON_1__] });
            type(boxesOf(rowsOf('presets')[0]).suffix, '\\nNew suffix ');
            out(await flushSave());
            """,
            PAGE_PRESETS[0],
            PAGE_PRESETS[1],
        )
        assert shown == [
            {
                "prompt_suffix_presets": [
                    {"phase": "review", "label": "", "suffix": "\nNew suffix "},
                    {"phase": "", "label": "Auth", "suffix": ""},
                ]
            }
        ]

    def test_a_line_with_nothing_in_it_is_not_sent_and_a_suffix_alone_is(
        self,
    ) -> None:
        shown = run_panel(
            """
            await open({ prompt_suffix_presets: [__JSON_0__, __JSON_1__] });
            const [first, second] = Array.from(rowsOf('presets')).map(boxesOf);
            type(first.suffix, '');
            type(first.phase, '');
            const emptied = (await flushSave())[0].prompt_suffix_presets;
            type(second.suffix, 'only a suffix');
            type(second.label, '');
            const alone = (await flushSave())[1].prompt_suffix_presets;
            out({ emptied, alone });
            """,
            {"phase": "p", "label": "", "suffix": "s"},
            PAGE_PRESETS[1],
        )
        assert shown["emptied"] == [{"phase": "", "label": "Auth", "suffix": ""}]
        assert shown["alone"] == [{"phase": "", "label": "", "suffix": "only a suffix"}]

    def test_leaving_a_condition_box_shows_what_the_server_keeps(self) -> None:
        shown = run_panel(
            """
            await open({ prompt_suffix_presets: [__JSON_0__] });
            const boxes = boxesOf(rowsOf('presets')[0]);
            leave(boxes.phase, '   review \\u3000');
            leave(boxes.label, '\\u00a0Auth\\u00a0');
            out({ phase: boxes.phase.value, label: boxes.label.value, saved: await flushSave() });
            """,
            {"phase": "p", "label": "l", "suffix": "s"},
        )
        assert shown["phase"] == "review"
        assert shown["label"] == "Auth"
        assert shown["saved"][0]["prompt_suffix_presets"][0]["phase"] == "review"
        assert shown["saved"][0]["prompt_suffix_presets"][0]["label"] == "Auth"

    def test_a_condition_box_cuts_at_the_limit_in_code_points(self) -> None:
        shown = run_panel(
            """
            await open({ prompt_suffix_presets: [__JSON_0__] });
            const boxes = boxesOf(rowsOf('presets')[0]);
            leave(boxes.phase, '😀'.repeat(40));
            leave(boxes.label, '😀'.repeat(30));
            out({ phase: Array.from(boxes.phase.value).length, label: Array.from(boxes.label.value).length });
            """,
            {"phase": "p", "label": "l", "suffix": "s"},
        )
        assert shown == {
            "phase": task_constants.LOOP_LABEL_MAX_LENGTH,
            "label": task_constants.HEADER_LABEL_MAX_LENGTH,
        }

    def test_a_child_of_the_list_that_is_not_a_row_of_ours_is_left_out_of_the_save(
        self,
    ) -> None:
        saved = run_panel(
            """
            await open({ ...follow('a'), prompt_suffix_presets: [__JSON_0__] });
            for (const kind of ['followups', 'presets']) {
              listOf(kind).appendChild(document.createElement('li'));
            }
            type(boxesOf(rowsOf('followups')[0]).text, 'b');
            type(boxesOf(rowsOf('presets')[0]).suffix, 'T');
            out(await flushSave());
            """,
            PAGE_PRESETS[0],
        )
        assert saved == [
            {
                "resubmit_followups": ["b"],
                "prompt_suffix_presets": [{**PAGE_PRESETS[0], "suffix": "T"}],
            }
        ]

    def test_a_child_of_the_list_that_is_not_a_row_of_ours_does_not_break_the_texts(
        self,
    ) -> None:
        # Nothing but the script writes into the lists; if something did, drawing the texts must not throw.
        shown = run_panel(
            """
            await open(follow('a'));
            listOf('followups').appendChild(document.createElement('li'));
            addButton('followups').dispatch('click');
            globalThis.__AIIA_rerenderSettingsDynamicText();
            out(rowsOf('followups').length);
            """
        )
        assert shown == 3

    def test_the_text_in_a_box_is_not_changed_while_the_person_is_typing(self) -> None:
        shown = run_panel(
            """
            await open({ prompt_suffix_presets: [__JSON_0__] });
            const boxes = boxesOf(rowsOf('presets')[0]);
            type(boxes.phase, ' still typing ');
            out(boxes.phase.value);
            """,
            {"phase": "p", "label": "l", "suffix": "s"},
        )
        assert shown == " still typing "

    def test_a_save_waits_for_the_debounce_and_goes_out_once(self) -> None:
        shown = run_panel(
            """
            await open(follow('a'));
            const box = boxesOf(rowsOf('followups')[0]).text;
            type(box, 'b');
            type(box, 'bc');
            type(box, 'bcd');
            const before = updates().length;
            const waiting = queued();
            const saved = await flushSave();
            out({ before, waiting, saved, after: queued() });
            """
        )
        assert shown == {
            "before": 0,
            "waiting": 1,
            "saved": [{"resubmit_followups": ["bcd"]}],
            "after": 0,
        }

    def test_both_lists_the_mode_and_the_boxes_around_go_out_in_one_save(self) -> None:
        shown = run_panel(
            """
            await open({ ...follow('a'), prompt_suffix_presets: [__JSON_0__] });
            type(boxesOf(rowsOf('followups')[0]).text, 'a2');
            type(boxesOf(rowsOf('presets')[0]).suffix, 's2');
            leave(mode, 'rotate');
            type(nodes.feedbackResubmitPrompt, 'Please answer');
            out(await flushSave());
            """,
            {"phase": "p", "label": "l", "suffix": "s"},
        )
        assert shown == [
            {
                "resubmit_followups": ["a2"],
                "prompt_suffix_presets": [{"phase": "p", "label": "l", "suffix": "s2"}],
                "resubmit_mode": "rotate",
                "resubmit_prompt": "Please answer",
            }
        ]

    def test_the_save_goes_to_the_feedback_route(self) -> None:
        shown = run_panel(
            """
            await open(follow('a'));
            type(boxesOf(rowsOf('followups')[0]).text, 'b');
            await flushSave();
            out(requests.filter((r) => r.body).map((r) => r.url));
            """
        )
        assert len(shown) == 1 and shown[0].endswith("/api/update-feedback-config")

    def test_the_mode_select_queues_a_mode_and_nothing_else(self) -> None:
        shown = run_panel(
            """
            await open(follow('a'));
            leave(mode, 'rotate');
            out(await flushSave());
            """
        )
        assert shown == [{"resubmit_mode": "rotate"}]

    def test_a_mode_nobody_knows_goes_back_to_the_default_in_the_box_and_in_the_save(
        self,
    ) -> None:
        shown = run_panel(
            """
            await open({ resubmit_mode: 'rotate' });
            leave(mode, 'bogus');
            out({ shown: mode.value, saved: await flushSave() });
            """
        )
        assert shown == {"shown": "escalate", "saved": [{"resubmit_mode": "escalate"}]}


@needs_node
class TestTheButtons:
    def test_move_up_swaps_the_rows_renumbers_them_and_saves_the_order(self) -> None:
        shown = run_panel(
            """
            await open(follow('a', 'b', 'c'));
            const second = rowsOf('followups')[1];
            buttonsOf(second)[0].dispatch('click');
            out({
              values: valuesOf('followups'),
              titles: Array.from(rowsOf('followups')).map((r) => titleOf(r).textContent),
              moved: rowsOf('followups')[0] === second,
              disabled: buttonsOf(second).map((b) => b.getAttribute('aria-disabled')),
              saved: await flushSave(),
              focusIsTheButton: focusedNode === buttonsOf(second)[0],
            });
            """
        )
        assert shown["values"] == ["b", "a", "c"]
        assert shown["titles"] == [
            "settings.feedback.followupRound|number=2",
            "settings.feedback.followupRound|number=3",
            "settings.feedback.followupRound|number=4",
        ]
        assert shown["moved"] is True, "the same row, moved: what was typed in it stays"
        assert shown["disabled"] == ["true", "false", None], "now the first row"
        assert shown["saved"] == [{"resubmit_followups": ["b", "a", "c"]}]
        assert shown["focusIsTheButton"] is True

    def test_move_down_swaps_the_rows_and_keeps_the_focus_on_the_button(self) -> None:
        shown = run_panel(
            """
            await open(follow('a', 'b', 'c'));
            const first = rowsOf('followups')[0];
            buttonsOf(first)[1].dispatch('click');
            out({
              values: valuesOf('followups'),
              moved: rowsOf('followups')[1] === first,
              saved: await flushSave(),
              focusIsTheButton: focusedNode === buttonsOf(first)[1],
              up: buttonsOf(first)[0].getAttribute('aria-disabled'),
              title: titleOf(first).textContent,
            });
            """
        )
        assert shown["values"] == ["b", "a", "c"]
        assert shown["moved"] is True
        assert shown["saved"] == [{"resubmit_followups": ["b", "a", "c"]}]
        assert shown["focusIsTheButton"] is True
        assert shown["up"] == "false"
        assert shown["title"] == "settings.feedback.followupRound|number=3"

    def test_the_last_row_moves_down_to_nowhere_and_the_first_up_to_nowhere(
        self,
    ) -> None:
        shown = run_panel(
            """
            await open(follow('a', 'b'));
            const [first, last] = Array.from(rowsOf('followups'));
            buttonsOf(first)[0].dispatch('click');
            buttonsOf(last)[1].dispatch('click');
            out({ values: valuesOf('followups'), queued: queued(), updates: updates().length });
            """
        )
        assert shown == {"values": ["a", "b"], "queued": 0, "updates": 0}

    def test_moving_the_last_line_down_does_not_throw_and_changes_nothing(self) -> None:
        shown = run_panel(
            """
            await open({ prompt_suffix_presets: [__JSON_0__, __JSON_1__] });
            const last = rowsOf('presets')[1];
            buttonsOf(last)[1].dispatch('click');
            out(valuesOf('presets').map((v) => v.phase || v.label));
            """,
            PAGE_PRESETS[0],
            PAGE_PRESETS[1],
        )
        assert shown == ["review", "Auth"]

    def test_the_lines_move_and_save_like_the_sentences(self) -> None:
        shown = run_panel(
            """
            await open({ prompt_suffix_presets: __JSON_0__ });
            buttonsOf(rowsOf('presets')[2])[0].dispatch('click');
            const saved = await flushSave();
            out({ order: valuesOf('presets').map((v) => v.phase || v.label),
                  saved: saved[0].prompt_suffix_presets.map((v) => v.phase || v.label),
                  titles: Array.from(rowsOf('presets')).map((r) => titleOf(r).textContent) });
            """,
            PAGE_PRESETS,
        )
        assert shown["order"] == ["review", "plan", "Auth"]
        assert shown["saved"] == ["review", "plan", "Auth"]
        assert shown["titles"] == [
            "settings.feedback.presetLine|number=1",
            "settings.feedback.presetLine|number=2",
            "settings.feedback.presetLine|number=3",
        ]

    def test_remove_takes_the_row_away_saves_and_focuses_the_row_that_took_its_place(
        self,
    ) -> None:
        shown = run_panel(
            """
            await open(follow('a', 'b', 'c'));
            const rows = Array.from(rowsOf('followups'));
            buttonsOf(rows[1])[2].dispatch('click');
            out({
              values: valuesOf('followups'),
              saved: await flushSave(),
              titles: Array.from(rowsOf('followups')).map((r) => titleOf(r).textContent),
              focusIsNextRow: focusedNode === boxesOf(rows[2]).text,
              count: nodes.settingsFollowupsCount.textContent,
              badge: nodes.settingsFollowupsBadge.textContent,
            });
            """
        )
        assert shown["values"] == ["a", "c"]
        assert shown["saved"] == [{"resubmit_followups": ["a", "c"]}]
        assert shown["titles"] == [
            "settings.feedback.followupRound|number=2",
            "settings.feedback.followupRound|number=3",
        ]
        assert shown["focusIsNextRow"] is True
        assert shown["count"] == "settings.feedback.promptListCount|count=2,max=20"
        assert shown["badge"] == "2"

    def test_removing_the_last_row_focuses_the_one_before(self) -> None:
        shown = run_panel(
            """
            await open(follow('a', 'b'));
            const rows = Array.from(rowsOf('followups'));
            buttonsOf(rows[1])[2].dispatch('click');
            out(focusedNode === boxesOf(rows[0]).text);
            """
        )
        assert shown is True

    def test_removing_the_only_row_focuses_the_add_button_and_shows_the_note(
        self,
    ) -> None:
        shown = run_panel(
            """
            await open(follow('a'));
            buttonsOf(rowsOf('followups')[0])[2].dispatch('click');
            out({
              focusIsAdd: focusedNode === addButton('followups'),
              rows: rowsOf('followups').length,
              empty: nodes.settingsFollowupsEmpty.hidden,
              badgeHidden: nodes.settingsFollowupsBadge.hidden,
              saved: await flushSave(),
            });
            """
        )
        assert shown == {
            "focusIsAdd": True,
            "rows": 0,
            "empty": False,
            "badgeHidden": True,
            "saved": [{"resubmit_followups": []}],
        }

    def test_removing_a_line_focuses_its_first_box(self) -> None:
        shown = run_panel(
            """
            await open({ prompt_suffix_presets: __JSON_0__ });
            const rows = Array.from(rowsOf('presets'));
            buttonsOf(rows[0])[2].dispatch('click');
            const saved = await flushSave();
            out({ focusIsNextRow: focusedNode === boxesOf(rows[1]).phase,
                  saved: saved[0].prompt_suffix_presets.length });
            """,
            PAGE_PRESETS,
        )
        assert shown == {"focusIsNextRow": True, "saved": 2}

    def test_add_appends_an_empty_row_and_focuses_its_first_box_and_saves_nothing(
        self,
    ) -> None:
        shown = run_panel(
            """
            await open(follow('a'));
            addButton('followups').dispatch('click');
            const rows = Array.from(rowsOf('followups'));
            out({
              values: valuesOf('followups'),
              focus: focusedNode === boxesOf(rows[1]).text,
              title: titleOf(rows[1]).textContent,
              queued: queued(), updates: updates().length,
              count: nodes.settingsFollowupsCount.textContent,
              empty: nodes.settingsFollowupsEmpty.hidden,
            });
            """
        )
        assert shown["values"] == ["a", ""]
        assert shown["focus"] is True
        assert shown["title"] == "settings.feedback.followupRound|number=3"
        assert (shown["queued"], shown["updates"]) == (0, 0), (
            "an empty row changes nothing the server keeps"
        )
        assert shown["count"] == "settings.feedback.promptListCount|count=2,max=20"
        assert shown["empty"] is True

    def test_add_to_an_empty_list_hides_the_note_and_focuses_the_row(self) -> None:
        shown = run_panel(
            """
            await open({});
            const before = nodes.settingsPresetsEmpty.hidden;
            addButton('presets').dispatch('click');
            const [row] = Array.from(rowsOf('presets'));
            out({ before, after: nodes.settingsPresetsEmpty.hidden,
                  focus: focusedNode === boxesOf(row).phase,
                  title: titleOf(row).textContent });
            """
        )
        assert shown == {
            "before": False,
            "after": True,
            "focus": True,
            "title": "settings.feedback.presetLine|number=1",
        }

    def test_what_is_typed_in_the_new_row_is_saved(self) -> None:
        shown = run_panel(
            """
            await open(follow('a'));
            addButton('followups').dispatch('click');
            type(boxesOf(rowsOf('followups')[1]).text, 'b');
            out(await flushSave());
            """
        )
        assert shown == [{"resubmit_followups": ["a", "b"]}]

    def test_the_twenty_first_row_is_refused(self) -> None:
        shown = run_panel(
            """
            await open(follow(...Array.from({ length: 19 }, (_, n) => 's' + n)));
            addButton('followups').dispatch('click');
            const afterTwenty = { rows: rowsOf('followups').length, disabled: addButton('followups').disabled };
            // the disabled button cannot be pressed, but the script must hold the line on its own
            addButton('followups').dispatch('click');
            out({ afterTwenty, rows: rowsOf('followups').length });
            """
        )
        assert shown == {"afterTwenty": {"rows": 20, "disabled": True}, "rows": 20}

    def test_removing_a_row_of_a_full_list_gives_the_add_button_back(self) -> None:
        shown = run_panel(
            """
            await open(follow(...Array.from({ length: 20 }, (_, n) => 's' + n)));
            const before = addButton('followups').disabled;
            buttonsOf(rowsOf('followups')[0])[2].dispatch('click');
            out([before, addButton('followups').disabled]);
            """
        )
        assert shown == [True, False]

    def test_the_add_button_of_the_lines_adds_a_line(self) -> None:
        shown = run_panel(
            """
            await open({ prompt_suffix_presets: [__JSON_0__] });
            addButton('presets').dispatch('click');
            out(valuesOf('presets'));
            """,
            PAGE_PRESETS[0],
        )
        assert shown == [PAGE_PRESETS[0], {"phase": "", "label": "", "suffix": ""}]

    def test_typing_after_the_table_has_gone_sends_nothing_and_throws_nothing(
        self,
    ) -> None:
        shown = run_panel(
            """
            await open(follow('a'));
            const box = boxesOf(rowsOf('followups')[0]).text;
            delete AIIAWebviewHelpers.PROMPT_LISTS;
            let thrown = null;
            try { type(box, 'b'); } catch (error) { thrown = String(error); }
            out({ thrown, queued: queued(), updates: updates().length });
            """
        )
        assert shown == {"thrown": None, "queued": 0, "updates": 0}

    def test_a_child_of_the_list_that_is_not_a_row_of_ours_does_not_take_the_focus(
        self,
    ) -> None:
        # The row that takes the place of a removed one has no box when something else wrote it into the list;
        # the focus goes to the add button then, and nothing throws.
        shown = run_panel(
            """
            await open(follow('a', 'b'));
            listOf('followups').appendChild(document.createElement('li'));
            let thrown = null;
            try { buttonsOf(rowsOf('followups')[1])[2].dispatch('click'); } catch (error) { thrown = String(error); }
            out({
              thrown, rows: rowsOf('followups').length,
              onAdd: focusedNode === addButton('followups'),
            });
            """
        )
        assert shown == {"thrown": None, "rows": 2, "onAdd": True}

    def test_a_press_on_a_button_of_a_row_that_is_gone_does_nothing(self) -> None:
        shown = run_panel(
            """
            await open(follow('a', 'b'));
            const [first] = Array.from(rowsOf('followups'));
            const removeFirst = buttonsOf(first)[2];
            removeFirst.dispatch('click');
            await flushSave();
            removeFirst.dispatch('click');
            buttonsOf(first)[0].dispatch('click');
            buttonsOf(first)[1].dispatch('click');
            out({ values: valuesOf('followups'), queued: queued(), updates: updates().length });
            """
        )
        assert shown == {"values": ["b"], "queued": 0, "updates": 1}

    def test_a_list_that_is_not_in_the_panel_is_neither_saved_nor_a_reason_to_throw(
        self,
    ) -> None:
        # Nothing was read is not the same as no rows: saving [] would empty the server's list.
        shown = run_panel(
            """
            await open(follow('a', 'b'));
            const [first] = Array.from(rowsOf('followups'));
            const box = boxesOf(first).text;
            const [up, down, remove] = buttonsOf(first);
            delete nodes.feedbackFollowupsList;
            const attempts = [
              () => type(box, 'c'),
              () => up.dispatch('click'),
              () => down.dispatch('click'),
              () => remove.dispatch('click'),
              () => addButton('followups').dispatch('click'),
              () => globalThis.__AIIA_rerenderSettingsDynamicText(),
            ];
            const thrown = attempts.map((attempt) => {
              try { attempt(); return null; } catch (error) { return String(error); }
            });
            out({ thrown, queued: queued(), updates: updates().length });
            """
        )
        assert shown == {"thrown": [None] * 6, "queued": 0, "updates": 0}

    def test_the_two_lists_do_not_touch_each_other(self) -> None:
        shown = run_panel(
            """
            await open({ ...follow('a', 'b'), prompt_suffix_presets: [__JSON_0__] });
            buttonsOf(rowsOf('followups')[0])[2].dispatch('click');
            out({ followups: valuesOf('followups'), presets: valuesOf('presets'),
                  saved: Object.keys((await flushSave())[0]) });
            """,
            PAGE_PRESETS[0],
        )
        assert shown == {
            "followups": ["b"],
            "presets": [PAGE_PRESETS[0]],
            "saved": ["resubmit_followups"],
        }

    def test_typing_in_a_new_row_after_the_others_were_removed_saves_the_one_row(
        self,
    ) -> None:
        shown = run_panel(
            """
            await open(follow('a', 'b'));
            buttonsOf(rowsOf('followups')[0])[2].dispatch('click');
            buttonsOf(rowsOf('followups')[0])[2].dispatch('click');
            addButton('followups').dispatch('click');
            type(boxesOf(rowsOf('followups')[0]).text, 'only');
            out(await flushSave());
            """
        )
        assert shown == [{"resubmit_followups": ["only"]}]


@needs_node
class TestTheSettingsDialog:
    def test_closing_the_settings_sends_what_is_waiting(self) -> None:
        shown = run_panel(
            """
            await open(follow('a'));
            type(boxesOf(rowsOf('followups')[0]).text, 'b');
            const before = updates().length;
            api.closeSettingsOverlay();
            await settle();
            out({ before, saved: updates(), queued: queued() });
            """
        )
        assert shown == {
            "before": 0,
            "saved": [{"resubmit_followups": ["b"]}],
            "queued": 0,
        }

    def test_the_boxes_of_the_rows_do_not_start_the_autosave_of_the_notifications(
        self,
    ) -> None:
        shown = run_panel(
            """
            await open(follow('a', 'b'));
            const box = boxesOf(rowsOf('followups')[0]).text;
            const thrown = [];
            for (const kind of ['input', 'change']) {
              try { panel.dispatch(kind, { target: box }); } catch (error) { thrown.push(String(error)); }
            }
            for (const kind of ['input', 'change']) {
              try { panel.dispatch(kind, { target: mode }); } catch (error) { thrown.push(String(error)); }
            }
            out({ thrown, notifyTimers: __timers.filter((timer) => timer.ms === 500).length });
            """
        )
        assert shown == {"thrown": [], "notifyTimers": 0}


@needs_node
class TestLanguage:
    def test_switching_the_language_writes_the_texts_again_without_rebuilding_the_rows(
        self,
    ) -> None:
        shown = run_panel(
            """
            await open({ ...follow('a', 'b'), prompt_suffix_presets: __JSON_0__ });
            const rows = [...rowsOf('followups'), ...rowsOf('presets')];
            const typed = boxesOf(rowsOf('followups')[0]).text;
            type(typed, 'typed after');
            language = 'de:';
            globalThis.__AIIA_rerenderSettingsDynamicText();
            const snapshot = (kind) => Array.from(rowsOf(kind)).map((row) => ({
              title: titleOf(row).textContent,
              buttons: buttonsOf(row).map((b) => b.getAttribute('aria-label')),
              titles: buttonsOf(row).map((b) => b.getAttribute('title')),
            }));
            const line = boxesOf(rowsOf('presets')[0]);
            out({
              followups: snapshot('followups'), presets: snapshot('presets'),
              same: [...rowsOf('followups'), ...rowsOf('presets')].every((row, i) => row === rows[i]),
              typed: typed.value,
              placeholder: typed.getAttribute('placeholder'),
              label: typed.getAttribute('aria-label'),
              captions: [
                rowsOf('presets')[0].children[1].children[0].children[0].children[0].textContent,
                rowsOf('presets')[0].children[1].children[0].children[1].children[0].textContent,
                rowsOf('presets')[0].children[1].children[1].children[0].textContent,
              ],
              placeholders: [line.phase, line.label, line.suffix].map((b) => b.getAttribute('placeholder')),
              group: rowsOf('presets')[0].children[1].getAttribute('aria-label'),
              count: [nodes.settingsFollowupsCount.textContent, nodes.settingsPresetsCount.textContent],
            });
            """,
            PAGE_PRESETS,
        )
        assert shown["same"] is True
        assert shown["typed"] == "typed after"
        assert [row["title"] for row in shown["followups"]] == [
            "de:settings.feedback.followupRound|number=2",
            "de:settings.feedback.followupRound|number=3",
        ]
        assert shown["followups"][0]["buttons"] == [
            "de:settings.feedback.followupMoveUp|number=2",
            "de:settings.feedback.followupMoveDown|number=2",
            "de:settings.feedback.followupRemove|number=2",
        ]
        assert shown["followups"][0]["titles"] == shown["followups"][0]["buttons"]
        assert [row["title"] for row in shown["presets"]] == [
            f"de:settings.feedback.presetLine|number={number}" for number in (1, 2, 3)
        ]
        assert shown["presets"][2]["buttons"][2] == (
            "de:settings.feedback.presetRemove|number=3"
        )
        assert shown["placeholder"] == "de:settings.feedback.followupPlaceholder"
        assert shown["label"] == "de:settings.feedback.followupRound|number=2"
        assert shown["captions"] == [
            "de:settings.feedback.presetPhase",
            "de:settings.feedback.presetLabel",
            "de:settings.feedback.presetSuffix",
        ]
        assert shown["placeholders"] == [
            "de:settings.feedback.presetPhasePlaceholder",
            "de:settings.feedback.presetLabelPlaceholder",
            "de:settings.feedback.presetSuffixPlaceholder",
        ]
        assert shown["group"] == "de:settings.feedback.presetLine|number=1"
        assert shown["count"] == [
            "de:settings.feedback.promptListCount|count=2,max=20",
            "de:settings.feedback.promptListCount|count=3,max=20",
        ]

    def test_a_language_switch_before_any_answer_does_not_throw(self) -> None:
        shown = run_panel(
            """
            await api.openSettings();
            language = 'de:';
            globalThis.__AIIA_rerenderSettingsDynamicText();
            out(nodes.settingsFollowupsCount.textContent);
            """
        )
        assert shown == "de:settings.feedback.promptListCount|count=0,max=20"


@needs_node
class TestWithoutTheHelpers:
    def test_the_folds_are_hidden_and_nothing_is_sent_for_them(self) -> None:
        shown = run_panel(
            """
            await open({ ...follow('a'), resubmit_mode: 'rotate', frontend_countdown: 60, resubmit_prompt: 'P' });
            addButton('followups').dispatch('click');
            addButton('presets').dispatch('click');
            leave(mode, 'rotate');
            out({
              folds: [nodes.settingsFollowupsFold.hidden, nodes.settingsPresetsFold.hidden],
              rows: [rowsOf('followups').length, rowsOf('presets').length],
              queued: queued(), updates: updates().length,
              countdown: nodes.feedbackCountdown.value, prompt: nodes.feedbackResubmitPrompt.value,
              mode: mode.value,
            });
            """,
            helpers=False,
        )
        assert shown == {
            "folds": [True, True],
            "rows": [0, 0],
            "queued": 0,
            "updates": 0,
            "countdown": "60",
            "prompt": "P",
            "mode": "rotate",
        }

    def test_a_language_switch_does_not_throw(self) -> None:
        shown = run_panel(
            """
            await open(follow('a'));
            language = 'de:';
            globalThis.__AIIA_rerenderSettingsDynamicText();
            out('fine');
            """,
            helpers=False,
        )
        assert shown == "fine"

    def test_the_other_boxes_still_save(self) -> None:
        shown = run_panel(
            """
            await open({});
            type(nodes.feedbackResubmitPrompt, 'Please answer');
            out(await flushSave());
            """,
            helpers=False,
        )
        assert shown == [{"resubmit_prompt": "Please answer"}]

    @pytest.mark.parametrize("missing", ["the table", "the helpers"])
    def test_the_rest_of_the_answer_is_still_used(self, missing: str) -> None:
        # A failure inside the lists must not cost the countdown, the two prompts or the path of the file.
        shown = run_panel(
            """
            if (__JSON_0__) delete AIIAWebviewHelpers.PROMPT_LISTS;
            serverMeta = { config_file: '/etc/aiia/config.toml' };
            await open({ ...follow('a'), frontend_countdown: 77, resubmit_prompt: 'P', prompt_suffix: 'S' });
            out({
              path: nodes.settingsConfigPath.value, countdown: nodes.feedbackCountdown.value,
              prompt: nodes.feedbackResubmitPrompt.value, suffix: nodes.feedbackPromptSuffix.value,
            });
            """,
            missing == "the table",
            helpers=missing == "the table",
        )
        assert shown == {
            "path": "/etc/aiia/config.toml",
            "countdown": "77",
            "prompt": "P",
            "suffix": "S",
        }

    def test_the_helpers_of_an_older_build_without_the_table_count_as_missing(
        self,
    ) -> None:
        # An extension host that shipped a newer panel script with an older helpers file must not break:
        # without the table of the two lists the folds are hidden.
        shown = run_panel(
            """
            delete AIIAWebviewHelpers.PROMPT_LISTS;
            await open(follow('a'));
            out({
              folds: [nodes.settingsFollowupsFold.hidden, nodes.settingsPresetsFold.hidden],
              rows: rowsOf('followups').length, mode: mode.disabled,
            });
            """,
            helpers=True,
        )
        assert shown == {"folds": [True, True], "rows": 0, "mode": False}


# --------------------------------------------------------------------------------------------------
# (C) The markup, the texts, the style and the documents
# --------------------------------------------------------------------------------------------------


def _panel_locale(language: str) -> dict[str, Any]:
    path = (
        PANEL_LOCALES / "_pseudo" / "pseudo.json"
        if language == "_pseudo"
        else PANEL_LOCALES / f"{language}.json"
    )
    return json.loads(path.read_text(encoding="utf-8"))["settings"]["feedback"]


def _page_locale(language: str) -> dict[str, Any]:
    return json.loads((WEB_LOCALES / f"{language}.json").read_text(encoding="utf-8"))[
        "settings"
    ]


def _placeholders(text: str) -> set[str]:
    return set(re.findall(r"\{\{\s*(\w+)\s*\}\}", text))


@pytest.fixture(scope="module")
def markup() -> str:
    """The part of ``webview.ts`` that is the feedback group of the settings panel."""
    text = WEBVIEW_TS.read_text(encoding="utf-8")
    start = text.index('data-i18n="settings.feedback.title"')
    end = text.index('data-i18n="settings.config.title"')
    return text[start:end]


class TestTheMarkup:
    def test_every_id_the_script_uses_is_in_the_markup_once(self, markup: str) -> None:
        wanted = [
            *(value for ids in IDS.values() for value in ids.values()),
            MODE_BOX,
            "settingsResubmitModeHint",
        ]
        for element_id in wanted:
            assert markup.count(f'id="{element_id}"') == 1, element_id

    def test_each_fold_sits_after_the_box_it_belongs_to(self, markup: str) -> None:
        order = [
            'id="feedbackCountdown"',
            'id="feedbackResubmitPrompt"',
            'id="settingsFollowupsFold"',
            'id="feedbackPromptSuffix"',
            'id="settingsPresetsFold"',
        ]
        positions = [markup.index(marker) for marker in order]
        assert positions == sorted(positions)

    def test_both_folds_are_closed_details_with_a_summary(self, markup: str) -> None:
        for name in ("settingsFollowupsFold", "settingsPresetsFold"):
            opening = re.search(rf'<details\b[^>]*\bid="{name}"[^>]*>', markup)
            assert opening is not None, name
            assert 'class="settings-prompt-fold"' in opening.group(0)
            assert " open" not in opening.group(0), "a fold starts closed"
            block = markup[opening.start() : markup.index("</details>", opening.end())]
            assert re.search(r'<summary class="settings-prompt-fold-summary">', block)

    def test_a_badge_is_hidden_until_there_is_a_row(self, markup: str) -> None:
        for name in ("settingsFollowupsBadge", "settingsPresetsBadge"):
            tag = re.search(rf'<span\b[^>]*\bid="{name}"[^>]*>', markup)
            assert tag is not None, name
            assert " hidden" in tag.group(0)
            assert 'class="settings-prompt-fold-badge"' in tag.group(0)

    def test_a_list_is_described_by_its_note_and_counts_in_a_status(
        self, markup: str
    ) -> None:
        for ids in IDS.values():
            list_tag = re.search(rf'<ol\b[^>]*\bid="{ids["list"]}"[^>]*>', markup)
            assert list_tag is not None
            assert f'aria-describedby="{ids["intro"]}"' in list_tag.group(0)
            assert 'class="settings-prompt-list"' in list_tag.group(0)
            count_tag = re.search(rf'<span\b[^>]*\bid="{ids["count"]}"[^>]*>', markup)
            assert count_tag is not None
            assert 'role="status"' in count_tag.group(0)
            add_tag = re.search(rf'<button\b[^>]*\bid="{ids["add"]}"[^>]*>', markup)
            assert add_tag is not None
            assert 'type="button"' in add_tag.group(0), "never a submit button"
            assert "settings-action secondary" in add_tag.group(0)

    def test_every_description_points_at_an_element_that_exists(
        self, markup: str
    ) -> None:
        for target in re.findall(r'aria-describedby="([^"]+)"', markup):
            for element_id in target.split():
                assert f'id="{element_id}"' in markup, element_id

    def test_the_mode_select_offers_the_modes_of_the_server(self, markup: str) -> None:
        select = re.search(
            rf'<select\b[^>]*\bid="{MODE_BOX}"[^>]*>(.*?)</select>', markup, re.S
        )
        assert select is not None
        options = re.findall(r'<option value="([^"]*)"([^>]*)>', select.group(1))
        assert [value for value, _ in options] == list(prompt_switching.RESUBMIT_MODES)
        assert 'for="feedbackResubmitMode"' in markup, "the select has a label"

    def test_a_text_of_the_markup_and_its_translation_key_agree(
        self, markup: str
    ) -> None:
        pairs = re.findall(r'data-i18n="([^"]+)">\$\{tl\("([^"]+)"\)\}', markup)
        assert pairs, "the markup has texts"
        for translated, written in pairs:
            assert translated == written
        used = {key for key, _ in pairs}
        for name in PROMPT_KEYS:
            if name in {
                "followupRound",
                "followupPlaceholder",
                "followupMoveUp",
                "followupMoveDown",
                "followupRemove",
                "presetLine",
                "presetPhase",
                "presetPhasePlaceholder",
                "presetLabel",
                "presetLabelPlaceholder",
                "presetSuffix",
                "presetSuffixPlaceholder",
                "presetMoveUp",
                "presetMoveDown",
                "presetRemove",
                "promptListCount",
            }:
                continue  # drawn by the script, one row at a time
            assert f"settings.feedback.{name}" in used, name

    def test_every_key_is_used_by_the_markup_or_the_script(self) -> None:
        sources = WEBVIEW_TS.read_text(encoding="utf-8") + SETTINGS_UI_JS.read_text(
            encoding="utf-8"
        )
        for name in PROMPT_KEYS:
            assert f'"settings.feedback.{name}"' in sources, name

    def test_the_script_asks_for_the_keys_by_their_full_names(self) -> None:
        # check_i18n_orphan_keys looks for t("...") calls with the whole key in them.
        source = SETTINGS_UI_JS.read_text(encoding="utf-8")
        for name in PROMPT_KEYS:
            if f'tl("settings.feedback.{name}")' in WEBVIEW_TS.read_text(
                encoding="utf-8"
            ):
                continue
            assert f't("settings.feedback.{name}"' in source, name

    def test_the_script_never_builds_markup_from_text(self) -> None:
        source = SETTINGS_UI_JS.read_text(encoding="utf-8")
        start = source.index("const PROMPT_LIST_IDS")
        end = source.index("function _queueFeedbackConfigSaveFromUi")
        editor = source[start:end]
        for forbidden in ("innerHTML", "outerHTML", "insertAdjacentHTML", "eval("):
            assert forbidden not in editor, forbidden


class TestTheTexts:
    @pytest.mark.parametrize("language", [*LANGUAGES, "_pseudo"])
    def test_every_key_is_there_and_is_text(self, language: str) -> None:
        locale = _panel_locale(language)
        for name in PROMPT_KEYS:
            assert isinstance(locale.get(name), str) and locale[name].strip(), (
                language,
                name,
            )

    def test_the_placeholders_are_the_same_in_every_language(self) -> None:
        for name in PROMPT_KEYS:
            wanted = _placeholders(_panel_locale("en")[name])
            for language in (*LANGUAGES, "_pseudo"):
                assert _placeholders(_panel_locale(language)[name]) == wanted, (
                    language,
                    name,
                )

    def test_the_placeholders_are_the_ones_the_script_passes(self) -> None:
        wanted = {
            "followupRound": {"number"},
            "followupMoveUp": {"number"},
            "followupMoveDown": {"number"},
            "followupRemove": {"number"},
            "presetLine": {"number"},
            "presetMoveUp": {"number"},
            "presetMoveDown": {"number"},
            "presetRemove": {"number"},
            "promptListCount": {"count", "max"},
        }
        for name in PROMPT_KEYS:
            assert _placeholders(_panel_locale("en")[name]) == wanted.get(name, set())

    @pytest.mark.parametrize("language", LANGUAGES)
    def test_the_panel_says_what_the_page_of_the_web_ui_says(
        self, language: str
    ) -> None:
        panel, page = _panel_locale(language), _page_locale(language)
        for name in PROMPT_KEYS:
            assert panel[name] == page[name], (language, name)

    def test_the_chinese_texts_are_chinese_and_the_english_are_not(self) -> None:
        for name in PROMPT_KEYS:
            assert not CJK.search(_panel_locale("en")[name]), name
            for language in ("zh-CN", "zh-TW"):
                text = re.sub(r"\{\{\s*\w+\s*\}\}", "", _panel_locale(language)[name])
                if name == "promptListCount":
                    continue  # "{{count}} / {{max}}": no words
                assert CJK.search(text), (language, name)

    def test_the_types_file_has_every_key(self) -> None:
        types = I18N_TYPES.read_text(encoding="utf-8")
        for name in PROMPT_KEYS:
            assert f'"settings.feedback.{name}"' in types, name

    def test_the_pseudo_locale_marks_every_text_and_keeps_the_placeholders(
        self,
    ) -> None:
        for name in PROMPT_KEYS:
            original = _panel_locale("en")[name]
            pseudo = _panel_locale("_pseudo")[name]
            assert pseudo != original or not re.search(r"[A-Za-z]", original), name
            assert _placeholders(pseudo) == _placeholders(original), name


def _css() -> str:
    return re.sub(r"/\*.*?\*/", "", WEBVIEW_CSS.read_text(encoding="utf-8"), flags=re.S)


def _rules() -> dict[str, dict[str, str]]:
    """Selector -> declarations of every plain rule (a later rule overrides an earlier one)."""
    rules: dict[str, dict[str, str]] = {}
    for selectors, body in re.findall(r"([^{}]+)\{([^{}]*)\}", _css()):
        declarations = {
            name.strip(): value.strip()
            for name, _, value in (
                part.partition(":") for part in body.split(";") if ":" in part
            )
        }
        for selector in selectors.split(","):
            selector = " ".join(selector.split())
            rules.setdefault(selector, {}).update(declarations)
    return rules


class TestTheStyle:
    def test_the_arrow_is_drawn_once_and_turns_when_the_fold_opens(self) -> None:
        rules = _rules()
        closed = rules[".settings-prompt-fold-summary::before"]
        assert closed["transform"] == "rotate(-45deg)"
        assert "border-right" in closed and "border-bottom" in closed
        opened = rules[
            ".settings-prompt-fold[open] > .settings-prompt-fold-summary::before"
        ]
        assert opened["transform"] == "rotate(45deg)"
        summary = rules[".settings-prompt-fold-summary"]
        assert summary["list-style"] == "none"
        assert (
            rules[".settings-prompt-fold-summary::-webkit-details-marker"]["display"]
            == "none"
        )

    def test_the_summary_and_the_buttons_keep_a_focus_ring(self) -> None:
        rules = _rules()
        for selector in (
            ".settings-prompt-fold-summary:focus-visible",
            ".settings-prompt-btn:focus-visible",
        ):
            assert "var(--vscode-focusBorder)" in rules[selector]["outline"], selector

    def test_a_button_that_cannot_be_used_does_not_light_up(self) -> None:
        rules = _rules()
        hover = rules['.settings-prompt-btn:hover:not([aria-disabled="true"])']
        assert re.search(
            r"var\(\s*--vscode-toolbar-hoverBackground\s*,", hover["background"]
        )
        disabled = rules['.settings-prompt-btn[aria-disabled="true"]']
        assert float(disabled["opacity"]) < 1
        assert disabled["cursor"] == "not-allowed"

    def test_every_theme_variable_of_the_folds_is_one_the_stylesheet_uses_elsewhere_too(
        self,
    ) -> None:
        # A mistyped name is a variable nobody defines: the declaration is dropped and the theme is ignored.
        own = " ".join(
            value
            for selector, declarations in _rules().items()
            if "settings-prompt" in selector
            for value in declarations.values()
        )
        names = sorted(set(re.findall(r"--vscode-[\w-]+", own)))
        assert len(names) >= 4, names
        for name in names:
            pattern = re.escape(name) + r"(?![\w-])"
            assert len(re.findall(pattern, _css())) > len(re.findall(pattern, own)), (
                name
            )

    def test_the_badge_takes_the_colours_of_the_theme_and_hides(self) -> None:
        rules = _rules()
        badge = rules[".settings-prompt-fold-badge"]
        assert badge["background"] == "var(--vscode-badge-background)"
        assert badge["color"] == "var(--vscode-badge-foreground)"
        assert rules[".settings-prompt-fold-badge[hidden]"]["display"] == "none"

    def test_a_field_inside_a_fold_does_not_sit_on_a_card_of_its_own(self) -> None:
        rules = _rules()
        field = rules[".settings-prompt-fold .settings-field"]
        assert field["padding"] == "0"
        assert field["border"] == "0"
        assert field["background"] == "none"

    def test_rows_are_divided_by_a_line_and_not_boxed(self) -> None:
        rules = _rules()
        divider = rules[".settings-prompt-row + .settings-prompt-row"]
        assert "var(--vscode-panel-border)" in divider["border-top"]
        row = rules.get(".settings-prompt-row", {})
        assert "border" not in row and "background" not in row

    def test_an_empty_list_takes_no_room(self) -> None:
        assert _rules()[".settings-prompt-list:empty"]["display"] == "none"

    def test_the_two_condition_boxes_share_a_line(self) -> None:
        conditions = _rules()[".settings-prompt-conditions"]
        assert conditions["display"] == "grid"
        assert conditions["grid-template-columns"] == "repeat(2, minmax(0, 1fr))"

    def test_the_icons_and_the_buttons_have_a_size(self) -> None:
        rules = _rules()
        assert rules[".settings-prompt-icon"]["width"] == "14px"
        assert rules[".settings-prompt-icon"]["height"] == "14px"
        assert rules[".settings-prompt-icon"]["pointer-events"] == "none"
        button = rules[".settings-prompt-btn"]
        assert button["width"] == button["height"] == "24px"
        assert button["cursor"] == "pointer"

    def test_every_class_the_markup_and_the_script_use_has_a_rule_and_the_reverse(
        self,
    ) -> None:
        used = set(
            re.findall(
                r"settings-prompt-[a-z-]+",
                WEBVIEW_TS.read_text(encoding="utf-8")
                + SETTINGS_UI_JS.read_text(encoding="utf-8"),
            )
        )
        styled = set(re.findall(r"\.(settings-prompt-[a-z-]+)", _css()))
        assert used == styled, used ^ styled


class TestTheDocuments:
    def test_the_configuration_pages_say_the_panel_has_the_folds(self) -> None:
        english = CONFIGURATION_DOCS[0].read_text(encoding="utf-8")
        chinese = CONFIGURATION_DOCS[1].read_text(encoding="utf-8")
        assert (
            "The settings panel of the VS Code extension has the same two folds"
            in english
        )
        assert "VS Code 扩展的设置面板在“反馈”分组里有同样的两个折叠区" in chinese

    def test_the_readmes_name_the_folds_the_way_the_panel_does(self) -> None:
        english, chinese = (path.read_text(encoding="utf-8") for path in READMES)
        panel_en, panel_zh = _panel_locale("en"), _panel_locale("zh-CN")
        assert f"**{panel_en['followupsSummary']}**" in english
        assert f"**{panel_en['presetsSummary']}**" in english
        assert f"**{panel_zh['followupsSummary']}**" in chinese
        assert f"**{panel_zh['presetsSummary']}**" in chinese
        assert "**Feedback**" in english and "**反馈**" in chinese
