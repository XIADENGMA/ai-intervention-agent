"""If audio cannot play yet, give up after a short wait instead of blocking until the first click.

``AudioContext`` stays locked until the person interacts with the page; ``resume()`` before that
may never settle. Awaiting it made every chime wait for the first click and pile up. The fallback
also started buffers on a locked context and released them only at unlock.

Now playback waits 0.3 s for a running context and records ``audio_locked`` when it does not run;
the fallback skips buffers on non-running contexts; the first click, key, or touch unlocks the
context (handlers detach while running and return when Safari-style suspend happens).

Runs ``notification-manager.js`` in Node ``vm`` with a hand-wound clock and a stand-in context:
locked at start, ``resume()`` settles only during a gesture, buffers started while locked play at
unlock.
"""

from __future__ import annotations

import json
import shutil
import subprocess
from pathlib import Path
from typing import Any

import pytest

REPO_ROOT = Path(__file__).resolve().parent.parent
NOTIFICATION_MANAGER_JS = (
    REPO_ROOT
    / "src"
    / "ai_intervention_agent"
    / "static"
    / "js"
    / "notification-manager.js"
)

needs_node = pytest.mark.skipif(
    shutil.which("node") is None, reason="node runtime unavailable"
)

UNLOCK_EVENTS = ["click", "keydown", "touchend"]

_HARNESS = r"""
const fs = require('fs');
const vm = require('vm');
const code = fs.readFileSync(__PATH__, 'utf8')
  + '\nglobalThis.__notificationManager = notificationManager;';
const CONFIG = __CONFIG__;
const quiet = () => {};

// -- the page's clock, store and events -------------------------------------------------------
const store = {};
const timers = new Map();
let nextTimer = 1;
const docListeners = {};
let gesture = false;
const pendingResumes = [];
const contexts = [];
const audioPlays = [];

function fire(ms) {
  for (const [id, timer] of Array.from(timers)) {
    if (timer.ms === ms) {
      timers.delete(id);
      timer.fn();
    }
  }
}
// A gesture the browser counts runs its handlers inside it and then lets every context that was
// waiting for it run; one it does not count (Escape) only runs the handlers.
function dispatch(type, counts = true) {
  gesture = counts;
  try {
    (docListeners[type] || []).slice().forEach((entry) => entry.fn({ type }));
  } finally {
    gesture = false;
  }
  if (counts) pendingResumes.splice(0).forEach((run) => run());
}
const listenerTypes = () => Object.keys(docListeners).filter((type) => docListeners[type].length).sort();
const flush = async () => { for (let i = 0; i < 40; i += 1) await Promise.resolve(); };
async function peek(promise) {
  const box = { settled: false };
  promise.then((value) => { box.settled = true; box.value = value; },
               (error) => { box.settled = true; box.error = String(error); });
  await flush();
  return Object.assign({}, box);  // as it stands now: the promise may settle later
}
const events = () => JSON.parse(store['ai-intervention-fallback-events'] || '[]').map((e) => e.data.reason);

// -- the audio of the browser -----------------------------------------------------------------
class FakeAudioContext {
  constructor() {
    this.state = CONFIG.state;
    this.sampleRate = 44100;
    this.destination = {};
    this.played = [];
    this.held = [];
    this.resumeCalls = 0;
    this.listeners = {};
    contexts.push(this);
  }
  addEventListener(type, fn) { (this.listeners[type] = this.listeners[type] || []).push(fn); }
  removeEventListener(type, fn) { this.listeners[type] = (this.listeners[type] || []).filter((f) => f !== fn); }
  setState(state) {
    this.state = state;
    if (state === 'running') { this.played.push(...this.held); this.held = []; }
    (this.listeners.statechange || []).slice().forEach((fn) => fn({ type: 'statechange' }));
  }
  resume() {
    this.resumeCalls += 1;
    if (this.state === 'running') return Promise.resolve();
    if (CONFIG.resume === 'reject') return Promise.reject(new Error('resume refused'));
    if (CONFIG.resume === 'stays') return Promise.resolve();  // answers, yet does not run (an iOS quirk)
    if (CONFIG.resume === 'quick' || gesture) { this.setState('running'); return Promise.resolve(); }
    return new Promise((resolve) => { pendingResumes.push(() => { this.setState('running'); resolve(); }); });
  }
  createBufferSource() {
    const context = this;
    return {
      buffer: null,
      connect() {},
      addEventListener() {},
      start() { (context.state === 'running' ? context.played : context.held).push(this.buffer && this.buffer.name); },
    };
  }
  createGain() { return { gain: { value: 1 }, connect() {} }; }
  createBuffer(channels, length) { return { name: 'synth', getChannelData() { return new Float32Array(length); } }; }
  async decodeAudioData() { return { name: 'decoded' }; }
}

const sandbox = {
  Audio: function Audio(url) {
    this.play = () => { audioPlays.push(String(url)); return Promise.resolve(); };
  },
  AudioContext: FakeAudioContext,
  Blob: function Blob() {},
  CustomEvent: function CustomEvent() {},
  Date, Error, JSON, Map, Math, Number, Object, Promise, RegExp, String, Array, Set,
  Float32Array, Uint8Array, ArrayBuffer,
  console: { debug: quiet, warn: quiet, error: quiet, info: quiet, log: quiet },
  document: {
    title: 'AI Intervention Agent',
    hidden: false,
    hasFocus() { return true; },
    addEventListener(type, fn, options) { (docListeners[type] = docListeners[type] || []).push({ fn, options }); },
    removeEventListener(type, fn) { docListeners[type] = (docListeners[type] || []).filter((entry) => entry.fn !== fn); },
  },
  localStorage: {
    getItem(key) { return key in store ? store[key] : null; },
    setItem(key, value) { store[key] = String(value); },
    removeItem(key) { delete store[key]; },
  },
  location: { href: 'http://127.0.0.1:18924/', hostname: '127.0.0.1', origin: 'http://127.0.0.1:18924' },
  navigator: { userAgent: 'node' },
  atob: globalThis.atob,
  fetch: async () => ({ arrayBuffer: async () => new ArrayBuffer(4) }),
  setInterval() { return 1; },
  clearInterval() {},
  setTimeout(fn, ms) { const id = nextTimer++; timers.set(id, { fn, ms }); return id; },
  clearTimeout(id) { timers.delete(id); },
  dispatchEvent() {},
  showNewTaskVisualHint() {},
  isSecureContext: true,
};
sandbox.window = sandbox;
vm.createContext(sandbox);
vm.runInContext(code, sandbox);
const manager = sandbox.__notificationManager;
const out = (value) => process.stdout.write(JSON.stringify(value));
"""


def _run(
    case_js: str, *, state: str = "suspended", resume: str = "locked"
) -> dict[str, Any]:
    config = json.dumps({"state": state, "resume": resume})
    script = (
        _HARNESS.replace("__PATH__", json.dumps(str(NOTIFICATION_MANAGER_JS))).replace(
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
        ["node", "-e", script], capture_output=True, text=True, timeout=60
    )
    assert proc.returncode == 0, (
        f"node exited {proc.returncode}\nstdout={proc.stdout!r}\nstderr={proc.stderr!r}"
    )
    return json.loads(proc.stdout)


# ---------------------------------------------------------------------------------------------
# A sound waits a third of a second for a locked context, then is given up
# ---------------------------------------------------------------------------------------------


@needs_node
def test_a_locked_context_gives_up_the_sound_after_a_third_of_a_second() -> None:
    result = _run(
        """
        await manager.initAudio();
        const context = contexts[0];
        const call = manager.playSound();
        const early = await peek(call);
        const waiting = Array.from(timers.values()).map((timer) => timer.ms);
        fire(300);
        const late = await peek(call);
        out({ early, waiting, late, held: context.held.length, played: context.played.length,
              events: events() });
        """
    )
    assert result == {
        "early": {"settled": False},
        "waiting": [300],
        "late": {"settled": True, "value": False},
        "held": 0,
        "played": 0,
        "events": ["audio_locked"],
    }


@needs_node
def test_a_page_nobody_has_used_is_not_asked_to_resume_at_all() -> None:
    # The browser logs a warning for every ``resume()`` on such a page, and the answer is known:
    # the context stays locked. The sound is given up at once and the unlock handlers wait.
    result = _run(
        """
        sandbox.navigator.userActivation = { hasBeenActive: false, isActive: false };
        await manager.initAudio();
        const context = contexts[0];
        const value = await manager.playSound();
        out({ value, resumeCalls: context.resumeCalls, timers: timers.size, held: context.held.length,
              played: context.played.length, events: events(), listeners: listenerTypes() });
        """
    )
    assert result == {
        "value": False,
        "resumeCalls": 0,
        "timers": 0,
        "held": 0,
        "played": 0,
        "events": ["audio_locked"],
        "listeners": UNLOCK_EVENTS,
    }


@needs_node
def test_a_page_that_has_been_used_is_still_asked_to_resume() -> None:
    result = _run(
        """
        sandbox.navigator.userActivation = { hasBeenActive: true, isActive: false };
        await manager.initAudio();
        const context = contexts[0];
        const call = manager.playSound();
        await flush();
        const waiting = Array.from(timers.values()).map((timer) => timer.ms);
        fire(300);
        const late = await peek(call);
        out({ waiting, late, resumeCalls: context.resumeCalls });
        """
    )
    assert result == {
        "waiting": [300],
        "late": {"settled": True, "value": False},
        "resumeCalls": 1,
    }


@needs_node
def test_the_first_click_on_an_unused_page_unlocks_the_next_sound() -> None:
    result = _run(
        """
        const activation = { hasBeenActive: false, isActive: false };
        sandbox.navigator.userActivation = activation;
        await manager.initAudio();
        const context = contexts[0];
        const first = await manager.playSound();
        activation.hasBeenActive = true;
        dispatch('click');
        await flush();
        const second = await manager.playSound();
        out({ first, second, state: context.state, played: context.played.length,
              resumeCalls: context.resumeCalls });
        """
    )
    assert result == {
        "first": False,
        "second": True,
        "state": "running",
        "played": 1,
        "resumeCalls": 1,
    }


@needs_node
def test_sounds_given_up_do_not_play_late_together_at_the_first_click() -> None:
    result = _run(
        """
        await manager.initAudio();
        const context = contexts[0];
        const calls = [manager.playSound(), manager.playSound(), manager.playSound()];
        await flush();
        fire(300);
        const afterTimeout = await Promise.all(calls.map(peek));
        dispatch('click');
        await flush();
        out({ afterTimeout, state: context.state, played: context.played.length,
              held: context.held.length });
        """
    )
    assert result == {
        "afterTimeout": [{"settled": True, "value": False}] * 3,
        "state": "running",
        "played": 0,
        "held": 0,
    }


@needs_node
def test_a_context_that_wakes_in_time_plays_the_sound_and_leaves_no_timer() -> None:
    result = _run(
        """
        await manager.initAudio();
        const context = contexts[0];
        const value = await manager.playSound();
        out({ value, played: context.played.length, timers: timers.size,
              resumeCalls: context.resumeCalls });
        """,
        resume="quick",
    )
    assert result == {"value": True, "played": 1, "timers": 0, "resumeCalls": 1}


@needs_node
def test_a_running_context_plays_at_once_without_a_timer() -> None:
    result = _run(
        """
        await manager.initAudio();
        const context = contexts[0];
        const value = await manager.playSound();
        out({ value, played: context.played.length, timers: timers.size,
              resumeCalls: context.resumeCalls, listeners: listenerTypes() });
        """,
        state="running",
    )
    assert result == {
        "value": True,
        "played": 1,
        "timers": 0,
        "resumeCalls": 0,
        "listeners": [],
    }


@needs_node
def test_an_interrupted_context_is_resumed_like_a_suspended_one() -> None:
    result = _run(
        """
        await manager.initAudio();
        const context = contexts[0];
        const value = await manager.playSound();
        out({ value, state: context.state, played: context.played.length, held: context.held.length });
        """,
        state="interrupted",
        resume="quick",
    )
    assert result == {"value": True, "state": "running", "played": 1, "held": 0}


@needs_node
def test_a_refused_resume_still_falls_back_to_the_audio_element() -> None:
    result = _run(
        """
        await manager.initAudio();
        const context = contexts[0];
        const value = await manager.playSound();
        out({ value, played: context.played.length, held: context.held.length,
              audioPlays, events: events() });
        """,
        resume="reject",
    )
    assert result == {
        "value": True,
        "played": 0,
        "held": 0,
        "audioPlays": ["/sounds/deng.wav"],
        "events": ["resume_failed"],
    }


# ---------------------------------------------------------------------------------------------
# The fallback does not queue a sound on a context that is not running
# ---------------------------------------------------------------------------------------------


@needs_node
def test_the_fallback_does_not_start_a_buffer_on_a_locked_context() -> None:
    result = _run(
        """
        await manager.initAudio();
        const context = contexts[0];
        manager._synthBuffer = { name: 'synth' };
        const value = manager.playSoundFallback('default');
        dispatch('click');
        await flush();
        out({ value, held: context.held, played: context.played, audioPlays });
        """
    )
    # Nothing is held for the unlock; the audio element is the way left (it plays or is refused).
    assert result == {
        "value": True,
        "held": [],
        "played": [],
        "audioPlays": ["/sounds/deng.wav"],
    }


@needs_node
def test_the_fallback_plays_its_buffer_on_a_running_context() -> None:
    result = _run(
        """
        await manager.initAudio();
        const context = contexts[0];
        manager._synthBuffer = { name: 'synth' };
        const value = manager.playSoundFallback('default');
        out({ value, played: context.played, audioPlays });
        """,
        state="running",
    )
    assert result == {"value": True, "played": ["synth"], "audioPlays": []}


# ---------------------------------------------------------------------------------------------
# The first gesture unlocks the context
# ---------------------------------------------------------------------------------------------


@needs_node
def test_the_first_click_unlocks_the_audio_and_the_next_sound_plays_at_once() -> None:
    result = _run(
        """
        await manager.initAudio();
        const context = contexts[0];
        const installed = listenerTypes();
        const passive = Object.values(docListeners).flat().map((entry) => entry.options && entry.options.passive);
        dispatch('click');
        await flush();
        const afterClick = { listeners: listenerTypes(), state: context.state,
                             resumeCalls: context.resumeCalls };
        const sound = await peek(manager.playSound());
        out({ installed, passive, afterClick, sound, played: context.played.length, timers: timers.size });
        """
    )
    assert result == {
        "installed": UNLOCK_EVENTS,
        "passive": [True, True, True],
        "afterClick": {"listeners": [], "state": "running", "resumeCalls": 1},
        "sound": {"settled": True, "value": True},
        "played": 1,
        "timers": 0,
    }


@needs_node
def test_a_key_the_browser_does_not_count_keeps_the_handlers_in_place() -> None:
    result = _run(
        """
        await manager.initAudio();
        const context = contexts[0];
        dispatch('keydown', false);
        await flush();
        const afterEscape = { listeners: listenerTypes(), state: context.state };
        dispatch('keydown', true);
        await flush();
        out({ afterEscape, listeners: listenerTypes(), state: context.state });
        """
    )
    assert result == {
        "afterEscape": {"listeners": UNLOCK_EVENTS, "state": "suspended"},
        "listeners": [],
        "state": "running",
    }


@needs_node
def test_a_resume_that_answers_without_running_keeps_the_handlers_in_place() -> None:
    result = _run(
        """
        await manager.initAudio();
        const context = contexts[0];
        CONFIG.resume = 'stays';
        dispatch('click', false);
        await flush();
        const afterFirst = { listeners: listenerTypes(), state: context.state };
        CONFIG.resume = 'quick';
        dispatch('click');
        await flush();
        out({ afterFirst, listeners: listenerTypes(), state: context.state });
        """
    )
    assert result == {
        "afterFirst": {"listeners": UNLOCK_EVENTS, "state": "suspended"},
        "listeners": [],
        "state": "running",
    }


@needs_node
def test_a_context_that_stops_running_is_unlocked_again_by_the_next_touch() -> None:
    result = _run(
        """
        await manager.initAudio();
        const context = contexts[0];
        dispatch('click');
        await flush();
        const unlocked = listenerTypes();
        context.setState('interrupted');
        const interrupted = listenerTypes();
        dispatch('touchend');
        await flush();
        out({ unlocked, interrupted, after: listenerTypes(), state: context.state });
        """
    )
    assert result == {
        "unlocked": [],
        "interrupted": UNLOCK_EVENTS,
        "after": [],
        "state": "running",
    }


@needs_node
def test_a_page_whose_audio_already_runs_adds_no_handlers() -> None:
    result = _run(
        """
        await manager.initAudio();
        out({ listeners: listenerTypes(), statechange: (contexts[0].listeners.statechange || []).length });
        """,
        state="running",
    )
    # The state is still watched: a context that is interrupted later is unlocked again.
    assert result == {"listeners": [], "statechange": 1}
