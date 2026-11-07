"""R1037: the counter of the answer box counts bytes, against the limit the server gives it.

The counter under the answer box counted characters, and its colours came from two fixed numbers,
800,000 and 1,000,000 characters (R166: they followed ``MAX_MESSAGE_LENGTH``, which is the limit of
the *question* an agent sends, not of the answer).  The answer is a text field of a
``multipart/form-data`` request, and Werkzeug answers ``413`` for a text field of more than
``MAX_FORM_MEMORY_SIZE`` bytes (500,000 unless configured): the counter stayed grey at 500,001
bytes and the answer was refused, and the 413 said "488.3 KB per text field" to somebody who had
only ever seen a number of characters.

Now the number is bytes, as the request carries them: UTF-8, with every line break (the text area
holds LF) as CR LF, which is how a browser puts a text field in a multipart body; the text is
trimmed first, as ``submitFeedback`` trims it.  The limit is the server's: ``MAX_TEXT_FIELD_BYTES``
is set as ``MAX_FORM_MEMORY_SIZE`` and the page puts the configured value on the counter as
``data-max-bytes``.  From 80 % of it the label shows ``used / limit`` and turns amber, over it red;
without a limit (none written, or not a whole number above zero) the counter only counts.  (The
user's decision 47A.)

Pattern: C (runtime) and A (server) - the real ``feedback_char_counter.js`` in a Node ``vm``; the
real Web UI app with the Flask test client; and, between the two, the bytes a spec-compliant
``FormData`` (Node's ``fetch``) really produces: the count must equal the size of the field in that
body, and a body the counter calls "at the limit" must be accepted by the server and one byte more
must be refused.
"""

from __future__ import annotations

import base64
import itertools
import json
import re
import shutil
import subprocess
from collections.abc import Iterator
from pathlib import Path
from typing import Any

import pytest
from flask.testing import FlaskClient

from ai_intervention_agent.task_queue_singleton import get_task_queue
from ai_intervention_agent.web_ui import WebFeedbackUI
from ai_intervention_agent.web_ui_routes import _request_body

REPO_ROOT = Path(__file__).resolve().parent.parent
COUNTER_JS = (
    REPO_ROOT
    / "src"
    / "ai_intervention_agent"
    / "static"
    / "js"
    / "feedback_char_counter.js"
)

needs_node = pytest.mark.skipif(
    shutil.which("node") is None, reason="node runtime unavailable"
)

LOOPBACK = {"REMOTE_ADDR": "127.0.0.1"}
MULTIPART = "multipart/form-data"
LIMIT = 500_000

_HARNESS = r"""
const fs = require('fs');
const vm = require('vm');
const code = fs.readFileSync(__PATH__, 'utf8');
const CONFIG = __CONFIG__;

function makeClassList() {
  const names = new Set();
  return {
    add(...list) { list.forEach((name) => names.add(name)); },
    remove(...list) { list.forEach((name) => names.delete(name)); },
    list() { return Array.from(names).sort(); },
  };
}
const textarea = { value: '', addEventListener() {}, removeEventListener() {} };
const counter = {
  hidden: true,
  textContent: '',
  classList: makeClassList(),
  getAttribute(name) {
    return name === 'data-max-bytes' && CONFIG.limit !== null ? CONFIG.limit : null;
  },
};
const i18nCalls = [];
const sandbox = {
  // The grouping of the digits is the browser's business: pin it so that the labels can be compared.
  Intl: { NumberFormat: function NumberFormat() {
    return { format: (n) => String(n).replace(/\B(?=(\d{3})+(?!\d))/g, ',') };
  } },
  JSON, Math, Number, String, Object, Array, Set, RegExp,
  console: { debug() {}, warn() {}, error() {}, log() {} },
  document: {
    readyState: 'complete',
    addEventListener() {},
    getElementById(id) {
      if (id === 'feedback-text') return textarea;
      if (id === 'feedback-char-counter') return counter;
      return null;
    },
  },
  window: null,
};
sandbox.window = sandbox;
if (CONFIG.i18n) {
  sandbox.AIIA_I18N = { t(key, params) { i18nCalls.push({ key, params }); return CONFIG.i18n(key, params); } };
}
vm.createContext(sandbox);
vm.runInContext(code, sandbox);
const api = sandbox.window.AIIA_FEEDBACK_CHAR_COUNTER;
// What the box shows after the person has typed ``text``.
function type(text) {
  textarea.value = text;
  const bytes = api.updateCounter(textarea, counter);
  return { bytes, hidden: counter.hidden, text: counter.textContent, classes: counter.classList.list() };
}
const out = (value) => process.stdout.write(JSON.stringify(value));
"""


def _run(
    case_js: str,
    *,
    limit: str | None = str(LIMIT),
    i18n: str | None = None,
    target: int | None = None,
) -> Any:
    config = (
        "{ limit: "
        + json.dumps(limit)
        + ", i18n: "
        + (i18n if i18n is not None else "null")
        + ", target: "
        + json.dumps(target)
        + " }"
    )
    script = (
        _HARNESS.replace("__PATH__", json.dumps(str(COUNTER_JS))).replace(
            "__CONFIG__", config
        )
        + "\n(async () => {\n"
        + case_js
        + "\n})().catch((error) => {\n"
        + "  process.stderr.write(String((error && error.stack) || error));\n"
        + "  process.exit(1);\n"
        + "});\n"
    )
    proc = subprocess.run(
        ["node", "-e", script], capture_output=True, text=True, timeout=120
    )
    assert proc.returncode == 0, (
        f"node exited {proc.returncode}\nstdout={proc.stdout!r}\nstderr={proc.stderr!r}"
    )
    return json.loads(proc.stdout)


# ---------------------------------------------------------------------------------------------
# What is counted: the bytes of the request
# ---------------------------------------------------------------------------------------------


@needs_node
def test_the_count_is_bytes_not_characters() -> None:
    result = _run(
        """
        const texts = {
          ascii: 'hello',
          twoBytes: 'ééé',
          cjk: '中文',
          emoji: '😀',
          mixed: 'a😀é中',
          loneHigh: '\\ud83d',
          loneLow: '\\ude00',
          highThenLetter: '\\ud83dx',
          lowThenHigh: '\\ude00\\ud83d',
        };
        out(Object.fromEntries(Object.entries(texts).map(([name, text]) => [name, type(text).bytes])));
        """
    )
    assert result == {
        "ascii": 5,
        "twoBytes": 6,
        "cjk": 6,
        "emoji": 4,  # one pair of UTF-16 units, four bytes
        "mixed": 10,
        "loneHigh": 3,  # no UTF-8 form of its own: sent as U+FFFD
        "loneLow": 3,
        "highThenLetter": 4,
        "lowThenHigh": 6,
    }


@needs_node
def test_a_line_break_is_two_bytes_because_a_form_sends_it_as_crlf() -> None:
    result = _run(
        """
        const texts = { lf: 'a\\nb', blank: 'a\\n\\nb', crlf: 'a\\r\\nb', cr: 'a\\rb', two: 'a\\r\\n\\r\\nb', mixed: 'a\\n\\r\\rb' };
        out(Object.fromEntries(Object.entries(texts).map(([name, text]) => [name, type(text).bytes])));
        """
    )
    assert result == {"lf": 4, "blank": 6, "crlf": 4, "cr": 4, "two": 6, "mixed": 8}


@needs_node
def test_the_text_is_measured_as_the_page_sends_it_trimmed() -> None:
    result = _run(
        """
        out({
          padded: type('  hi  \\n').bytes,
          inside: type(' a \\n b ').bytes,
          blank: type('   \\n\\t ').bytes,
        });
        """
    )
    # "a \n b" inside: a, space, CR LF, space, b
    assert result == {"padded": 2, "inside": 6, "blank": 0}


@needs_node
def test_a_box_with_nothing_to_send_hides_the_counter() -> None:
    result = _run(
        """
        const shown = type('abc');
        const blank = type(' \\n ');
        const empty = type('');
        out({ shown, blank, empty });
        """
    )
    assert result["shown"] == {
        "bytes": 3,
        "hidden": False,
        "text": "3 bytes",
        "classes": [],
    }
    for name in ("blank", "empty"):
        assert result[name] == {
            "bytes": 0,
            "hidden": True,
            "text": "",
            "classes": [],
        }


@needs_node
def test_the_count_is_the_size_of_the_field_a_browser_puts_in_the_body() -> None:
    """Compared with the body a spec-compliant ``FormData`` really makes, for 600 odd texts."""
    result = _run(
        """
        let seed = 20260307;
        const random = () => {
          seed = (seed + 0x6d2b79f5) | 0;
          let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
          t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
          return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
        };
        const alphabet = ['a', 'z', ' ', '\\t', '\\n', '\\r', '\\r\\n', '\\u00e9', '\\u0085', '\\u00a0',
                          '\\u4e2d', '\\u2028', '\\ufeff', '\\ud83d\\ude00', '\\ud83d', '\\ude00'];
        const fieldBytes = async (text) => {
          const size = async (value) => {
            const form = new FormData();
            form.append('feedback_text', value);
            return (await new Response(form).arrayBuffer()).byteLength;
          };
          return (await size(text)) - (await size(''));
        };
        const mismatches = [];
        let checked = 0;
        for (let round = 0; round < 600; round += 1) {
          const length = Math.floor(random() * 40);
          let text = '';
          for (let i = 0; i < length; i += 1) text += alphabet[Math.floor(random() * alphabet.length)];
          const counted = type(text).bytes;
          const sent = await fieldBytes(text.trim());
          checked += 1;
          if (counted !== sent && mismatches.length < 5) mismatches.push({ text, counted, sent });
        }
        out({ checked, mismatches });
        """
    )
    assert result == {"checked": 600, "mismatches": []}


# ---------------------------------------------------------------------------------------------
# The limit comes from the server; from 80 % of it the label and the colour say so
# ---------------------------------------------------------------------------------------------


@needs_node
def test_the_label_and_the_colour_follow_the_limit_the_server_wrote() -> None:
    result = _run(
        """
        const steps = {};
        for (const bytes of [1, 799, 800, 999, 1000, 1001, 5000]) {
          const shown = type('x'.repeat(bytes));
          steps[bytes] = { text: shown.text, classes: shown.classes };
        }
        out(steps)
        """,
        limit="1000",
    )
    assert result == {
        "1": {"text": "1 bytes", "classes": []},
        "799": {"text": "799 bytes", "classes": []},
        "800": {"text": "800 / 1,000 bytes", "classes": ["warn"]},
        "999": {"text": "999 / 1,000 bytes", "classes": ["warn"]},
        "1000": {"text": "1,000 / 1,000 bytes", "classes": ["warn"]},  # still accepted
        "1001": {"text": "1,001 / 1,000 bytes", "classes": ["danger"]},  # refused
        "5000": {"text": "5,000 / 1,000 bytes", "classes": ["danger"]},
    }


@needs_node
def test_the_warning_starts_at_exactly_eighty_percent_for_any_limit() -> None:
    result = _run(
        """
        const firstWarn = (limit) => {
          counter.getAttribute = () => String(limit);
          for (let bytes = 1; bytes <= limit; bytes += 1) {
            if (type('x'.repeat(bytes)).classes.includes('warn')) return bytes;
          }
          return null;
        };
        out([5, 10, 15, 100, 123, 1000, 1234].map((limit) => [limit, firstWarn(limit)]));
        """
    )
    # the smallest whole number of bytes that is at least four fifths of the limit
    assert result == [
        [limit, -(-limit * 4 // 5)] for limit in (5, 10, 15, 100, 123, 1000, 1234)
    ]


@needs_node
@pytest.mark.parametrize(
    "limit",
    [None, "", "abc", "0", "-5", "1.5", "1e3", "NaN", "99999999999999999999", "5 0"],
)
def test_without_a_usable_limit_the_counter_only_counts(limit: str | None) -> None:
    result = _run(
        """
        out({ small: type('x'.repeat(3)), big: type('x'.repeat(5000000)) });
        """,
        limit=limit,
    )
    assert result["small"] == {
        "bytes": 3,
        "hidden": False,
        "text": "3 bytes",
        "classes": [],
    }
    assert result["big"]["text"] == "5,000,000 bytes"
    assert result["big"]["classes"] == []


@needs_node
def test_only_a_whole_number_of_bytes_above_zero_is_a_limit() -> None:
    result = _run(
        """
        const read = (raw) => {
          counter.getAttribute = () => raw;
          return api._readLimit(counter);
        };
        out({
          plain: read('500000'),
          one: read('1'),
          padded: read(' 500000 '),
          empty: read(''),
          missing: read(null),
          zero: read('0'),
          negative: read('-5'),
          decimal: read('1.5'),
          exponent: read('1e3'),
          hex: read('0x10'),
          words: read('many'),
          inside: read('5 0'),
          huge: read('99999999999999999999'),
          largestSafe: read('9007199254740991'),
          noMethod: api._readLimit({}),
          noCounter: api._readLimit(null),
        });
        """
    )
    assert result == {
        "plain": 500000,
        "one": 1,
        "padded": 500000,
        "empty": None,
        "missing": None,
        "zero": None,
        "negative": None,
        "decimal": None,
        "exponent": None,
        "hex": None,
        "words": None,
        "inside": None,
        "huge": None,
        "largestSafe": 9007199254740991,
        "noMethod": None,
        "noCounter": None,
    }


@needs_node
def test_the_colour_goes_away_when_the_text_shrinks() -> None:
    result = _run(
        """
        const over = type('x'.repeat(1200)).classes;
        const near = type('x'.repeat(900)).classes;
        const fine = type('x'.repeat(100)).classes;
        const emptied = type('').classes;
        const again = type('x'.repeat(1200)).classes;
        const hiddenAgain = type('').hidden;
        out({ over, near, fine, emptied, again, hiddenAgain });
        """,
        limit="1000",
    )
    assert result == {
        "over": ["danger"],
        "near": ["warn"],
        "fine": [],
        "emptied": [],
        "again": ["danger"],
        "hiddenAgain": True,
    }


@needs_node
def test_the_label_comes_from_the_language_files() -> None:
    result = _run(
        """
        const small = type('hello');
        const near = type('x'.repeat(900));
        out({ small: small.text, near: near.text, calls: i18nCalls });
        """,
        limit="1000",
        i18n="(key, params) => '<' + key + '|' + params.size + '>'",
    )
    assert result["small"] == "<feedback.byteCounter|5>"
    assert result["near"] == "<feedback.byteCounter|900 / 1,000>"
    assert [call["key"] for call in result["calls"]] == ["feedback.byteCounter"] * 2


@needs_node
def test_a_missing_translation_falls_back_to_the_english_words() -> None:
    result = _run(
        """
        out(type('hello').text);
        """,
        i18n="(key) => key",
    )
    assert result == "5 bytes"


@needs_node
def test_the_module_exports_what_the_page_and_the_tests_use() -> None:
    result = _run(
        """
        out({
          keys: Object.keys(api).sort(),
          percent: api.WARN_PERCENT,
          classes: [api.WARN_CLASS, api.DANGER_CLASS],
          i18nKey: api.I18N_KEY,
          // the old character thresholds are gone: nothing fixed is compared with a count
          oldThresholds: [api.WARN_THRESHOLD, api.DANGER_THRESHOLD],
        });
        """
    )
    assert result["percent"] == 80
    assert result["classes"] == ["warn", "danger"]
    assert result["i18nKey"] == "feedback.byteCounter"
    assert result["oldThresholds"] == [None, None]
    assert {
        "TARGET_ID",
        "COUNTER_ID",
        "WARN_PERCENT",
        "WARN_CLASS",
        "DANGER_CLASS",
        "I18N_KEY",
        "_wireBytes",
        "_readLimit",
        "_formatCount",
        "_resolveLabel",
        "_applyThresholdClass",
        "updateCounter",
        "refresh",
        "init",
    } <= set(result["keys"])


# ---------------------------------------------------------------------------------------------
# The server: the limit is explicit, the page carries it, and 413 starts where the counter turns red
# ---------------------------------------------------------------------------------------------

_numbers = itertools.count(1)


@pytest.fixture(scope="module")
def ui() -> WebFeedbackUI:
    instance = WebFeedbackUI(
        prompt="r1037", task_id="r1037-ui", auto_resubmit_timeout=0, port=19937
    )
    instance.app.config["TESTING"] = True
    instance.limiter.enabled = False
    object.__setattr__(instance, "shutdown_server", lambda: None)
    return instance


@pytest.fixture
def client(ui: WebFeedbackUI) -> FlaskClient:
    return ui.app.test_client()


@pytest.fixture
def task() -> Iterator[str]:
    shared = get_task_queue()
    task_id = f"r1037-task-{next(_numbers)}"
    assert shared.add_task(task_id=task_id, prompt="p", auto_resubmit_timeout=0)
    try:
        yield task_id
    finally:
        if shared.get_task(task_id) is not None:
            shared.remove_task(task_id)


def _post(client: FlaskClient, task_id: str, **kwargs: Any) -> Any:
    return client.post(
        f"/api/tasks/{task_id}/submit",
        environ_base=LOOPBACK,
        headers={"Accept-Language": "en"},
        **kwargs,
    )


def _page(client: FlaskClient) -> str:
    response = client.get("/", environ_base=LOOPBACK, headers={"Accept-Language": "en"})
    assert response.status_code == 200
    return response.get_data(as_text=True)


def _counter_tag(html: str) -> str:
    match = re.search(r"<span[^>]*id=\"feedback-char-counter\"[^>]*>", html, re.DOTALL)
    assert match, "the page has no counter under the answer box"
    return match.group(0)


def test_the_limit_is_written_down_once_and_configured_explicitly(
    ui: WebFeedbackUI,
) -> None:
    assert _request_body.MAX_TEXT_FIELD_BYTES == LIMIT
    # the same number Flask would use if nothing were configured, now stated rather than assumed
    assert ui.app.config["MAX_FORM_MEMORY_SIZE"] == _request_body.MAX_TEXT_FIELD_BYTES


def test_the_configured_limit_follows_the_constant(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Flask's own default is the same number, so only a changed constant shows who sets it."""
    monkeypatch.setattr("ai_intervention_agent.web_ui.MAX_TEXT_FIELD_BYTES", 1234)
    instance = WebFeedbackUI(
        prompt="r1037", task_id="r1037-other", auto_resubmit_timeout=0, port=19938
    )
    assert instance.app.config["MAX_FORM_MEMORY_SIZE"] == 1234


def test_a_bare_instance_without_an_app_gives_an_empty_limit() -> None:
    """The context tests build the object without its constructor: nothing to read, no failure."""
    bare = object.__new__(WebFeedbackUI)
    context = bare._get_template_context()
    assert context["feedback_text_max_bytes"] == ""
    assert context["html_dir"] in ("ltr", "rtl")


def test_the_page_carries_the_limit_the_server_enforces(
    ui: WebFeedbackUI, client: FlaskClient
) -> None:
    assert 'data-max-bytes="500000"' in _counter_tag(_page(client))

    original = ui.app.config["MAX_FORM_MEMORY_SIZE"]
    try:
        ui.app.config["MAX_FORM_MEMORY_SIZE"] = 1234
        assert 'data-max-bytes="1234"' in _counter_tag(_page(client))
        for unlimited in (None, 0, -1, True, "many"):
            ui.app.config["MAX_FORM_MEMORY_SIZE"] = unlimited
            assert 'data-max-bytes=""' in _counter_tag(_page(client)), repr(unlimited)
    finally:
        ui.app.config["MAX_FORM_MEMORY_SIZE"] = original


def test_a_field_of_exactly_the_limit_is_taken_and_one_byte_more_is_not(
    client: FlaskClient, task: str
) -> None:
    refused = _post(
        client,
        task,
        data={"feedback_text": "x" * (LIMIT + 1), "selected_options": "[]"},
        content_type=MULTIPART,
    )
    assert refused.status_code == 413
    assert refused.get_json()["error"] == "payload_too_large"

    taken = _post(
        client,
        task,
        data={"feedback_text": "x" * LIMIT, "selected_options": "[]"},
        content_type=MULTIPART,
    )
    assert taken.status_code == 200, taken.get_data(as_text=True)[:200]


def test_the_limit_is_bytes_not_characters(client: FlaskClient, task: str) -> None:
    refused = _post(
        client,
        task,
        data={"feedback_text": "é" * (LIMIT // 2 + 1), "selected_options": "[]"},
        content_type=MULTIPART,
    )
    assert refused.status_code == 413

    taken = _post(
        client,
        task,
        data={"feedback_text": "é" * (LIMIT // 2), "selected_options": "[]"},
        content_type=MULTIPART,
    )
    assert taken.status_code == 200, taken.get_data(as_text=True)[:200]


_BODY_SCRIPT = """
const target = CONFIG.target;
const base = 'first line\\nsecond line \\u00e9 \\u4e2d \\ud83d\\ude00\\n\\nlast line';
const form = (text) => {
  const body = new FormData();
  body.append('feedback_text', text);
  body.append('selected_options', '[]');
  return new Response(body);
};
const size = async (text) => (await form(text).arrayBuffer()).byteLength;
const empty = await size('');
const pad = target - ((await size(base)) - empty);
if (pad < 0) throw new Error('the base text is already larger than the target');
const text = base + 'x'.repeat(pad);
const response = form(text.trim());
const body = Buffer.from(await response.arrayBuffer());
const shown = type(text);
out({
  text,
  fieldBytes: body.length - empty,
  counted: shown.bytes,
  classes: shown.classes,
  contentType: response.headers.get('content-type'),
  body: body.toString('base64'),
});
"""


@needs_node
@pytest.mark.parametrize(
    ("target", "classes", "status"),
    [(LIMIT - 1, ["warn"], 200), (LIMIT, ["warn"], 200), (LIMIT + 1, ["danger"], 413)],
)
def test_the_counter_turns_red_exactly_where_the_server_starts_to_refuse(
    client: FlaskClient, task: str, target: int, classes: list[str], status: int
) -> None:
    """A text with every kind of character and line break, sized so that the field in the body a
    browser builds has exactly ``target`` bytes: the counter says the same and the server agrees."""
    built = _run(_BODY_SCRIPT, target=target)
    assert built["fieldBytes"] == target
    assert built["counted"] == target
    assert built["classes"] == classes

    response = _post(
        client,
        task,
        data=base64.b64decode(built["body"]),
        content_type=built["contentType"],
    )
    assert response.status_code == status, response.get_data(as_text=True)[:200]
    if status == 200:
        stored = get_task_queue().get_task(task)
        assert stored is not None
        assert stored.result is not None
        # the browser's line breaks arrive as they were typed (R1020)
        assert stored.result["user_input"] == built["text"].strip()
    else:
        assert response.get_json()["error"] == "payload_too_large"
