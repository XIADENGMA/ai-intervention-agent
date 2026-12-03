"""移动端空态 Lottie 须稳定：canvas 渲染、无 CSS 反色滤镜、visibility 时 pause 而非销毁。

用 Node vm 跑真实 ``app.js``；lottie / fetch / ResizeObserver 为桩。真机闪烁靠手工确认。

After the cutover the page script of this feature is gone. This file keeps the tests of the files that stay.
"""

from __future__ import annotations

import json
import unittest
from pathlib import Path
from typing import Any

PRELUDE = r"""
const flush = () => new Promise((resolve) => setImmediate(resolve));

const ANIMATION = {
  v: '5.12.1', fr: 12, ip: 0, op: 72, w: 100, h: 100,
  layers: [{
    ty: 4,
    ks: { p: { a: 0, k: [50, 60, 0] } },
    shapes: [{ ty: 'gr', it: [
      { ty: 'sh', ks: { a: 0, k: { v: [[0, 0], [1, 1]] } } },
      { ty: 'fl', c: { a: 0, k: [0.25, 0.5, 0.75, 1] }, o: { a: 0, k: 100 } },
      { ty: 'st', c: { a: 1, k: [{ t: 0, s: [1, 0, 0, 1], e: [0, 1, 0, 0.5] }] }, o: { a: 0, k: 100 } },
      { ty: 'tr' },
    ] }],
  }],
};
const LIGHT_FILL = [0.25, 0.5, 0.75, 1];
const DARK_FILL = [0.75, 0.5, 0.25, 1];
const fillOf = (data) => data.layers[0].shapes[0].it[1].c.k;
const strokeOf = (data) => data.layers[0].shapes[0].it[2].c.k[0];

const warnings = [];
const errors = [];
sandbox.console.warn = (...args) => warnings.push(args.map(String).join(' '));
sandbox.console.error = (...args) => errors.push(args.map(String).join(' '));
sandbox.document.querySelector = () => null;
sandbox.document.querySelectorAll = () => [];

function makeContainer(width = 120, height = 120) {
  const el = sandbox.document.createElement('div');
  el.id = 'hourglass-lottie';
  el.offsetWidth = width;
  el.offsetHeight = height;
  Object.defineProperty(el, 'textContent', {
    get() { return this._text || ''; },
    set(value) {
      this._text = String(value);
      this.children.forEach((child) => { child.parentNode = null; });
      this.children = [];
    },
  });
  sandbox.document.body.appendChild(el);
  return el;
}

function installLottie() {
  const log = { animations: [] };
  sandbox.lottie = {
    loadAnimation(options) {
      const listeners = {};
      const calls = { play: 0, pause: 0, resize: 0, destroy: 0, goToAndStop: [] };
      const animation = {
        options, calls, listeners,
        isLoaded: true,
        isPaused: options.autoplay === false,
        currentFrame: 0,
        containerWasEmpty: options.container.children.length === 0 && options.container.textContent === '',
        addEventListener(type, handler) { (listeners[type] = listeners[type] || []).push(handler); },
        play() { calls.play += 1; this.isPaused = false; },
        pause() { calls.pause += 1; this.isPaused = true; },
        resize() { calls.resize += 1; },
        destroy() { calls.destroy += 1; this.destroyed = true; },
        goToAndStop(frame, isFrame) { calls.goToAndStop.push([frame, isFrame]); this.currentFrame = frame; this.isPaused = true; },
      };
      log.animations.push(animation);
      return animation;
    },
  };
  return log;
}

function installFetch(behaviour = 'ok', text = JSON.stringify(ANIMATION)) {
  const urls = [];
  const state = { behaviour, text };
  sandbox.fetch = (url) => {
    urls.push(String(url));
    if (state.behaviour === 'reject') return Promise.reject(new Error('offline'));
    if (state.behaviour === 'http500') return Promise.resolve({ ok: false, status: 500, text: async () => 'oops' });
    if (state.behaviour === 'badjson') return Promise.resolve({ ok: true, status: 200, text: async () => '{not json' });
    return Promise.resolve({ ok: true, status: 200, text: async () => state.text });
  };
  return { urls, state };
}

function installDeferredFetch() {
  const urls = [];
  let release = null;
  sandbox.fetch = (url) => {
    urls.push(String(url));
    return new Promise((resolve) => {
      release = () => resolve({ ok: true, status: 200, text: async () => JSON.stringify(ANIMATION) });
    });
  };
  return { urls, release: () => release() };
}

function installResizeObserver() {
  const instances = [];
  sandbox.ResizeObserver = function ResizeObserver(callback) {
    this.callback = callback;
    this.observed = [];
    this.disconnected = false;
    this.observe = (el) => { this.observed.push(el); };
    this.disconnect = () => { this.disconnected = true; };
    instances.push(this);
  };
  return instances;
}

const fire = (bucket, type, event = {}) => (bucket[type] || []).forEach((handler) => handler(event));
const documentEvent = (type, event) => fire(sandbox.__documentListeners, type, event);
const windowEvent = (type, event) => fire(sandbox.__windowListeners, type, event);
const run = (source) => vm.runInContext(source, sandbox);
const setTheme = (theme) => sandbox.document.documentElement.setAttribute('data-theme', theme);
const setHidden = (hidden) => { sandbox.document.hidden = hidden; documentEvent('visibilitychange'); };
const setSize = (container, width, height) => { container.offsetWidth = width; container.offsetHeight = height; };
function themeChanged() {
  windowEvent('theme-changed', { detail: {} });
  const pending = sandbox.__timers.filter((timer) => !timer.cleared && timer.delay === 50);
  if (pending.length) sandbox.__runTimer(pending[pending.length - 1].id, false);
}
const done = (value) => process.stdout.write(JSON.stringify(value));
"""


REPO_ROOT = Path(__file__).resolve().parent.parent
STATIC = REPO_ROOT / "src" / "ai_intervention_agent" / "static"
SPROUT_JSON = STATIC / "lottie" / "sprout.json"


class TestAssetIsCoveredByTheInversion(unittest.TestCase):
    """Only static solid fills are inverted; a different asset must not slip by."""

    def test_sprout_json_uses_only_static_solid_fills(self) -> None:
        data = json.loads(SPROUT_JSON.read_text(encoding="utf-8"))
        seen: dict[str, int] = {}

        def walk(node: Any) -> None:
            if isinstance(node, list):
                for child in node:
                    walk(child)
            elif isinstance(node, dict):
                kind = node.get("ty")
                if isinstance(kind, str):
                    seen[kind] = seen.get(kind, 0) + 1
                # An expression is a string under "x"; "x" is a list in easing curves.
                assert not isinstance(node.get("x"), str), "expression found"
                if kind == "fl":
                    colour = node["c"]
                    assert colour["a"] == 0, "animated fill colour"
                    assert len(colour["k"]) == 4
                    assert all(isinstance(v, (int, float)) for v in colour["k"])
                    assert min(colour["k"]) >= 0 and max(colour["k"]) <= 1
                for value in node.values():
                    walk(value)

        walk(data)
        assert seen.get("fl", 0) > 0
        for unsupported in ("gf", "gs"):
            assert unsupported not in seen, (
                f"sprout.json now uses '{unsupported}' items; "
                "_invertLottieColors does not recolour gradients for the dark theme"
            )


if __name__ == "__main__":
    unittest.main()
