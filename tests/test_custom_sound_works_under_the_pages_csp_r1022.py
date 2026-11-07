"""R1022 — the custom notification sound can be uploaded, kept, and is the one heard.

Settings has an "upload audio" control under the name "Custom notification sound".  Two things
kept it from doing what it says:

* **The upload never worked on the real page.**  ``saveCustomSoundFromFile`` read the chosen file
  into a ``data:`` URI and then ``fetch()``-ed that URI to get the bytes back for a trial decode,
  and ``loadCustomSoundFromStorage`` did the same for the copy kept in ``localStorage``.  A
  ``fetch`` is a *connection*, and the page's Content-Security-Policy says ``connect-src 'self'``:
  the browser refuses a ``data:`` URL there ("Refused to connect to 'data:...' because it violates
  ... connect-src").  The ``catch`` turned the refusal into ``decode_failed``, so every file, a
  good WAV included, ended in "Could not decode this audio file." and nothing was kept (real
  Chromium on a throw-away server; decoding the very same bytes from the file or from the data
  URI by hand worked on the same page).  Every test of the feature stubbed ``fetch`` to always
  succeed, so none could notice.
* **Even a sound that was in place was not used for new requests.**  ``notifyNewTasks`` asked for
  ``playSound('default')``, the built-in chime; "Test" and an ordinary notification ask for no
  sound by name and get the custom one.  So the sound announced as "Custom sound active" stayed
  silent for the one notification people actually wait for (real Chromium with a custom buffer in
  place: new request -> ``default``, test notification -> ``custom``, ``playSound()`` ->
  ``custom``).

The bytes now come from the data URI itself (``atob``, no connection), and ``notifyNewTasks``
asks ``playSound()`` for no sound by name like every other notification.  An explicit
``playSound('default')`` still means the built-in sound.

Pattern: C (runtime) - the real ``notification-manager.js`` in a Node ``vm``.  ``fetch`` is
*browser-faithful*: it refuses what the page's real ``connect-src`` (read from
``SecurityMixin._build_csp_header``) does not allow, and for a ``data:`` URI that the policy
would allow it returns the real bytes.  The audio stand-in checks the bytes it is given
(``RIFF`` header) instead of accepting anything, and records which buffer is started.
"""

from __future__ import annotations

import base64
import json
import shutil
import struct
import subprocess
from pathlib import Path
from typing import Any

import pytest

from ai_intervention_agent.web_ui_security import SecurityMixin

REPO_ROOT = Path(__file__).resolve().parent.parent
NOTIFICATION_MANAGER_JS = (
    REPO_ROOT
    / "src"
    / "ai_intervention_agent"
    / "static"
    / "js"
    / "notification-manager.js"
)
STORAGE_KEY = "aiia.notif.customSound.v1"

needs_node = pytest.mark.skipif(
    shutil.which("node") is None, reason="node runtime unavailable"
)


def _connect_src() -> list[str]:
    """The sources the page's real policy allows after ``connect-src``."""
    header = SecurityMixin._build_csp_header("nonce")
    for directive in header.split(";"):
        name, _, sources = directive.strip().partition(" ")
        if name == "connect-src":
            return sources.split()
    raise AssertionError(f"no connect-src in {header!r}")


def _wav(extra: int = 0) -> bytes:
    """Bytes that look like a WAV file to the decoder stand-in; every byte value occurs."""
    payload = bytes((i * 37) % 256 for i in range(200 + extra))
    return b"RIFF" + struct.pack("<I", 36 + len(payload)) + b"WAVEfmt " + payload


def _file(
    data: bytes, name: str = "chime.wav", mime: str = "audio/wav"
) -> dict[str, Any]:
    return {
        "name": name,
        "type": mime,
        "size": len(data),
        "b64": base64.b64encode(data).decode("ascii"),
    }


def _data_uri(data: bytes, mime: str = "audio/wav") -> str:
    return f"data:{mime};base64," + base64.b64encode(data).decode("ascii")


_HARNESS = r"""
const fs = require('fs');
const vm = require('vm');
const code = fs.readFileSync(__PATH__, 'utf8')
  + '\nglobalThis.__notificationManager = notificationManager;';
const input = __INPUT__;
const connectSrc = __CONNECT_SRC__;
const STORAGE_KEY = __STORAGE_KEY__;
const PAGE_ORIGIN = 'http://127.0.0.1:18924';
const fetched = [];
const started = [];
const store = {};
const quiet = () => {};

// What the page's Content-Security-Policy lets ``fetch`` open.
function policyAllows(url) {
  const text = String(url);
  const scheme = /^([a-z][a-z0-9+.-]*):/i.exec(text);
  if (!scheme) return connectSrc.includes("'self'");
  const name = scheme[1].toLowerCase();
  if (name === 'data' || name === 'blob') return connectSrc.includes(name + ':');
  return text.startsWith(PAGE_ORIGIN + '/') && connectSrc.includes("'self'");
}

const sandbox = {
  Audio: function Audio() {},
  Blob: function Blob() {},
  CustomEvent: function CustomEvent() {},
  Date, Error, JSON, Map, Math, Number, Object, Promise, RegExp, String,
  console: { debug: quiet, warn: quiet, error: quiet, info: quiet, log: quiet },
  document: {
    title: 'AI Intervention Agent',
    hidden: false,
    hasFocus() { return true; },
    addEventListener() {},
    removeEventListener() {},
  },
  localStorage: {
    getItem(key) { return key in store ? store[key] : null; },
    setItem(key, value) { store[key] = String(value); },
    removeItem(key) { delete store[key]; },
  },
  navigator: { userAgent: 'node' },
  atob: globalThis.atob,
  FileReader: function FileReader() {
    this.readAsDataURL = (file) => {
      this.result = 'data:' + (file.type || 'application/octet-stream') + ';base64,' + file.b64;
      this.onload();
    };
  },
  fetch: async (url) => {
    fetched.push(String(url).slice(0, 24));
    if (!policyAllows(url)) throw new TypeError('Failed to fetch');
    const text = String(url);
    if (text.startsWith('data:')) {
      const bytes = Buffer.from(text.slice(text.indexOf(',') + 1), 'base64');
      return { arrayBuffer: async () => bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength) };
    }
    return { arrayBuffer: async () => new ArrayBuffer(4) };
  },
  setInterval() { return 1; },
  clearInterval() {},
  setTimeout(fn) { fn(); return 1; },
  clearTimeout() {},
  dispatchEvent() {},
  showNewTaskVisualHint() {},
  isSecureContext: true,
};
sandbox.window = sandbox;
vm.createContext(sandbox);
vm.runInContext(code, sandbox);
const manager = sandbox.__notificationManager;

// An audio context that decodes only what looks like a WAV file and says which buffer is started.
function makeAudio(duration) {
  const decoded = [];
  return {
    state: 'running',
    destination: {},
    decoded,
    async decodeAudioData(buffer) {
      if (Object.prototype.toString.call(buffer) !== '[object ArrayBuffer]') {
        throw new TypeError("Failed to execute 'decodeAudioData' on 'BaseAudioContext': parameter 1 is not of type 'ArrayBuffer'.");
      }
      const bytes = Array.from(new Uint8Array(buffer));
      decoded.push(bytes);
      if (String.fromCharCode(...bytes.slice(0, 4)) !== 'RIFF') {
        throw new Error('EncodingError: Unable to decode audio data');
      }
      return { duration: duration === undefined ? 1.5 : duration, __name: 'custom-decoded' };
    },
    createBufferSource() {
      const source = {
        buffer: null,
        connect() {},
        addEventListener() {},
        start() { started.push(source.buffer.__name); },
      };
      return source;
    },
    createGain() { return { gain: { value: 1 }, connect() {} }; },
  };
}

(async () => {
__SCENARIO__
})().catch((err) => {
  process.stderr.write(String(err && err.stack || err));
  process.exit(1);
});
"""


def _run(scenario: str, **given: Any) -> Any:
    script = (
        _HARNESS.replace("__PATH__", json.dumps(str(NOTIFICATION_MANAGER_JS)))
        .replace("__INPUT__", json.dumps(given))
        .replace("__CONNECT_SRC__", json.dumps(_connect_src()))
        .replace("__STORAGE_KEY__", json.dumps(STORAGE_KEY))
        .replace("__SCENARIO__", scenario)
    )
    proc = subprocess.run(
        ["node", "-e", script], capture_output=True, text=True, timeout=30, check=False
    )
    if proc.returncode != 0:
        raise AssertionError(f"node exited {proc.returncode}: {proc.stderr}")
    return json.loads(proc.stdout)


_UPLOAD = """
  manager.audioContext = makeAudio(input.duration);
  const result = await manager.saveCustomSoundFromFile(input.file);
  process.stdout.write(JSON.stringify({
    success: result.success,
    error: result.error || null,
    decoded: manager.audioContext.decoded,
    stored: STORAGE_KEY in store,
    hasBuffer: manager.audioBuffers.has('custom'),
    fetched,
  }));
"""

_RELOAD = """
  manager.audioContext = makeAudio();
  store[STORAGE_KEY] = JSON.stringify({
    name: 'chime.wav', mime: 'audio/wav', size: 1, uploadedAt: 1, dataUri: input.dataUri,
  });
  const loaded = await manager.loadCustomSoundFromStorage();
  process.stdout.write(JSON.stringify({
    loaded,
    decoded: manager.audioContext.decoded,
    hasBuffer: manager.audioBuffers.has('custom'),
    fetched,
  }));
"""


@needs_node
class TestTheUploadWorksUnderThePagesPolicy:
    def test_the_policy_in_force_refuses_a_connection_to_a_data_uri(self) -> None:
        """Probe: the stand-in refuses what the real page refuses, so the tests below are meaningful."""
        sources = _connect_src()
        assert "'self'" in sources
        assert "data:" not in sources

    def test_a_wav_file_is_taken(self) -> None:
        got = _run(_UPLOAD, file=_file(_wav()))
        assert got["error"] is None
        assert got["success"] is True

    @pytest.mark.parametrize("extra", [0, 1, 2])
    def test_the_decoder_gets_exactly_the_bytes_of_the_file(self, extra: int) -> None:
        data = _wav(extra)  # the length mod 3 decides how much base64 padding there is
        got = _run(_UPLOAD, file=_file(data))
        assert got["decoded"], "the decoder was never asked"
        assert all(seen == list(data) for seen in got["decoded"])

    def test_the_sound_is_kept_and_ready(self) -> None:
        got = _run(_UPLOAD, file=_file(_wav()))
        assert got["stored"] is True
        assert got["hasBuffer"] is True

    def test_no_connection_is_made_for_a_data_uri(self) -> None:
        got = _run(_UPLOAD, file=_file(_wav()))
        assert [url for url in got["fetched"] if url.startswith("data:")] == []

    def test_a_file_that_is_too_long_is_refused_before_anything_is_kept(self) -> None:
        got = _run(_UPLOAD, file=_file(_wav()), duration=31)
        assert got["error"] == "duration_too_long"
        assert got["stored"] is False
        assert got["hasBuffer"] is False

    def test_a_file_of_exactly_the_longest_length_is_taken(self) -> None:
        got = _run(_UPLOAD, file=_file(_wav()), duration=30)
        assert got["success"] is True

    def test_control_a_file_the_decoder_cannot_read_is_refused_and_nothing_is_kept(
        self,
    ) -> None:
        got = _run(_UPLOAD, file=_file(b"this is not audio at all"))
        assert got["error"] == "decode_failed"
        assert got["stored"] is False
        assert got["hasBuffer"] is False


@needs_node
class TestTheKeptSoundComesBackOnTheNextVisit:
    def test_the_stored_sound_is_loaded(self) -> None:
        got = _run(_RELOAD, dataUri=_data_uri(_wav()))
        assert got["loaded"] is True
        assert got["hasBuffer"] is True

    @pytest.mark.parametrize("extra", [0, 1, 2])
    def test_the_decoder_gets_exactly_the_stored_bytes(self, extra: int) -> None:
        data = _wav(extra)
        got = _run(_RELOAD, dataUri=_data_uri(data))
        assert got["decoded"] == [list(data)]

    def test_no_connection_is_made_for_a_data_uri(self) -> None:
        got = _run(_RELOAD, dataUri=_data_uri(_wav()))
        assert [url for url in got["fetched"] if url.startswith("data:")] == []

    @pytest.mark.parametrize(
        "entry",
        [
            "nonsense",
            "data:audio/wav;base64,@@@@",
            "data:audio/wav,RIFF",
            "data:audio/wav;base64,AAAA",
        ],
    )
    def test_control_a_stored_text_that_is_no_sound_does_not_break_the_page(
        self, entry: str
    ) -> None:
        got = _run(_RELOAD, dataUri=entry)
        assert got["loaded"] is False
        assert got["hasBuffer"] is False

    @pytest.mark.parametrize(
        "make",
        [
            # not declared base64: a data URI says its payload is text then, not these bytes
            lambda b64: "data:audio/wav," + b64,
            # no ``data:`` at the start: not a data URI at all
            lambda b64: "audio/wav;base64," + b64,
            lambda b64: "text/plain;base64," + b64,
        ],
        ids=["not-declared-base64", "no-data-scheme", "no-data-scheme-text"],
    )
    def test_control_only_a_base64_data_uri_is_a_sound(self, make: Any) -> None:
        # the payload is a perfectly good WAV in base64; what is around it is what is wrong
        got = _run(_RELOAD, dataUri=make(base64.b64encode(_wav()).decode("ascii")))
        assert got["loaded"] is False
        assert got["hasBuffer"] is False


_PLAY_FOR_NEW_TASKS = """
  manager.audioContext = makeAudio();
  manager.audioBuffers.set('default', { __name: 'default' });
  if (input.custom) manager.audioBuffers.set('custom', { __name: 'custom' });
  Object.assign(manager.config, input.config || {});
  manager.showNotification = async () => null;
  const result = await manager.notifyNewTasks({ count: input.count || 1, taskIds: ['t-1'], summary: 'hello' });
  process.stdout.write(JSON.stringify({ started, returned: Boolean(result) }));
"""


@needs_node
class TestNewRequestsPlayTheCustomSound:
    def test_a_new_request_plays_the_custom_sound_when_there_is_one(self) -> None:
        got = _run(_PLAY_FOR_NEW_TASKS, custom=True)
        assert got["started"] == ["custom"]

    def test_several_new_requests_still_make_one_sound(self) -> None:
        got = _run(_PLAY_FOR_NEW_TASKS, custom=True, count=3)
        assert got["started"] == ["custom"]

    def test_control_without_a_custom_sound_the_built_in_one_plays(self) -> None:
        got = _run(_PLAY_FOR_NEW_TASKS, custom=False)
        assert got["started"] == ["default"]

    @pytest.mark.parametrize(
        "config",
        [{"soundEnabled": False}, {"soundMute": True}, {"enabled": False}],
    )
    def test_control_a_page_with_the_sound_off_stays_silent(
        self, config: dict[str, Any]
    ) -> None:
        got = _run(_PLAY_FOR_NEW_TASKS, custom=True, config=config)
        assert got["started"] == []

    def test_control_an_ordinary_notification_plays_the_custom_sound(self) -> None:
        got = _run(
            """
            manager.audioContext = makeAudio();
            manager.audioBuffers.set('default', { __name: 'default' });
            manager.audioBuffers.set('custom', { __name: 'custom' });
            manager.showNotification = async () => null;
            await manager.sendNotification('title', 'message', {});
            process.stdout.write(JSON.stringify({ started }));
            """
        )
        assert got["started"] == ["custom"]

    def test_control_asking_for_the_built_in_sound_by_name_still_gets_it(self) -> None:
        got = _run(
            """
            manager.audioContext = makeAudio();
            manager.audioBuffers.set('default', { __name: 'default' });
            manager.audioBuffers.set('custom', { __name: 'custom' });
            await manager.playSound('default');
            process.stdout.write(JSON.stringify({ started }));
            """
        )
        assert got["started"] == ["default"]


@needs_node
class TestTheWholeRoundTrip:
    def test_an_uploaded_sound_is_what_a_new_request_plays(self) -> None:
        got = _run(
            """
            manager.audioContext = makeAudio();
            manager.audioBuffers.set('default', { __name: 'default' });
            manager.showNotification = async () => null;
            const saved = await manager.saveCustomSoundFromFile(input.file);
            await manager.notifyNewTasks({ count: 1, taskIds: ['t-1'], summary: 'hello' });
            process.stdout.write(JSON.stringify({ saved: saved.success, started }));
            """,
            file=_file(_wav()),
        )
        assert got["saved"] is True
        assert got["started"] == ["custom-decoded"]

    def test_after_a_restart_the_kept_sound_is_still_what_a_new_request_plays(
        self,
    ) -> None:
        got = _run(
            """
            manager.audioContext = makeAudio();
            manager.audioBuffers.set('default', { __name: 'default' });
            manager.showNotification = async () => null;
            store[STORAGE_KEY] = JSON.stringify({
              name: 'chime.wav', mime: 'audio/wav', size: 1, uploadedAt: 1, dataUri: input.dataUri,
            });
            await manager.loadCustomSoundFromStorage();
            await manager.notifyNewTasks({ count: 1, taskIds: ['t-1'], summary: 'hello' });
            process.stdout.write(JSON.stringify({ started }));
            """,
            dataUri=_data_uri(_wav()),
        )
        assert got["started"] == ["custom-decoded"]

    def test_control_removing_the_sound_brings_the_built_in_one_back(self) -> None:
        got = _run(
            """
            manager.audioContext = makeAudio();
            manager.audioBuffers.set('default', { __name: 'default' });
            manager.showNotification = async () => null;
            await manager.saveCustomSoundFromFile(input.file);
            manager.clearCustomSound();
            await manager.notifyNewTasks({ count: 1, taskIds: ['t-1'], summary: 'hello' });
            process.stdout.write(JSON.stringify({ started, stored: STORAGE_KEY in store }));
            """,
            file=_file(_wav()),
        )
        assert got["started"] == ["default"]
        assert got["stored"] is False
