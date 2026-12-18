"""离线页的插画：把 ``/static/lottie/overview.json`` 画在一块画布上。

文件是设计库导出的“逐帧翻页”Lottie：两个顶层预合成，里面每一帧是一个只活一帧的形状图层。
页面里有一个小播放器，只画这一类文件需要的子集（子集与 ``crates/aiia-ui-lottie`` 的一致）。
这里在一个小的 Node VM 里执行页面的内联脚本，用带记录的假画布看它画了什么：

* 帧由墙上的时钟决定，卡顿后直接跳到该在的那一帧，不补帧；一轮 240 帧循环播放，
  最后 12 帧淡出，接回开头时不是硬切；
* 层从后往前画，图层只在 ``[ip, op)`` 里画，预合成按 ``(时间 - st) / sr`` 换算内部时间并裁到
  自己的宽高；位置、锚点、缩放、旋转的顺序与 After Effects 一致；不透明度逐级相乘；
  一个填充涂它前面的所有路径；``hd`` 的层、组、路径都不画；
* 文件里的墨色和橙色换成页面的两种颜色（暗色主题里线稿因此是浅色），别的颜色按原值画；
* 减少动态效果时只画最后一帧、不起定时器；标签页在后台时停下，回来时从原来的帧接着播；
  画布按屏幕像素比（上限 2）取像素尺寸，窗口大小变了就重画；系统换主题时用新颜色重画；
* 文件取不到、不是 Lottie、画不出来、没有 ``Path2D`` 或 2D 画布时，页面显示静态兜底图，
  探测循环照常。

样式和标记的契约在 ``test_offline_page_is_friendly_r895``；探测循环本身（5 s、pagehide、
online）在 ``test_offline_reconnect_lifecycle_r452``；Service Worker 把这个文件存进离线缓存的
行为在 ``test_service_worker_keeps_the_offline_art_r1128``。
"""

from __future__ import annotations

import json
import textwrap
import unittest
from pathlib import Path

from tests.test_offline_reconnect_lifecycle_r452 import (
    _node_available,
    _offline_script,
    _run_node,
)

LOTTIE = (
    Path(__file__).resolve().parents[1]
    / "src"
    / "ai_intervention_agent"
    / "static"
    / "lottie"
    / "overview.json"
)

HARNESS = r"""
const vm = require('vm');
const fs = require('fs');
const code = __CODE__;
const realText = fs.readFileSync(__LOTTIE__, 'utf8');
const ART_URL = '/static/lottie/overview.json';
const STEP = 1000 / 12;

// ------------------------------------------------------------------ small Lottie files
const ZERO = [[0, 0], [0, 0], [0, 0], [0, 0]];
function square(x, y, size) {
  return { c: true, v: [[x, y], [x + size, y], [x + size, y + size], [x, y + size]], i: ZERO, o: ZERO };
}
function shapeItem(path, extra = {}) { return Object.assign({ ty: 'sh', ks: { a: 0, k: path } }, extra); }
function fillItem(color, extra = {}) {
  return Object.assign({ ty: 'fl', c: { a: 0, k: color }, o: { a: 0, k: 100 } }, extra);
}
function group(items, extra = {}, transform = {}) {
  return Object.assign({ ty: 'gr', it: items.concat([Object.assign({ ty: 'tr' }, transform)]) }, extra);
}
function layer(ip, op, shapes, extra = {}) {
  return Object.assign({ ty: 4, ip, op, st: 0, ks: {}, shapes }, extra);
}
function lottie(layers, extra = {}) {
  return Object.assign({ v: '5.12.1', fr: 12, ip: 0, op: 24, w: 100, h: 100, layers, assets: [] }, extra);
}
// One square per frame; the x of the square is the number of its frame.
function flipbook(frames) {
  const layers = [];
  for (let k = 0; k < frames; k += 1) {
    layers.push(layer(k, k + 1, [group([shapeItem(square(k, 0, 1)), fillItem([1, 0, 0, 1])])]));
  }
  return lottie(layers, { op: frames });
}
const INK = [0x13 / 255, 0x13 / 255, 0x14 / 255, 1];
const ACCENT = [0xd9 / 255, 0x77 / 255, 0x57 / 255, 1];

// ------------------------------------------------------------------ a canvas that writes down what it is asked
function identity() { return [1, 0, 0, 1, 0, 0]; }
function multiply(m, n) {
  return [
    m[0] * n[0] + m[2] * n[1], m[1] * n[0] + m[3] * n[1],
    m[0] * n[2] + m[2] * n[3], m[1] * n[2] + m[3] * n[3],
    m[0] * n[4] + m[2] * n[5] + m[4], m[1] * n[4] + m[3] * n[5] + m[5],
  ];
}
function apply(m, x, y) { return [m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]]; }
function boxOf(points) {
  const xs = points.map((p) => p[0]);
  const ys = points.map((p) => p[1]);
  return [Math.min(...xs), Math.min(...ys), Math.max(...xs), Math.max(...ys)].map((v) => Math.round(v * 1e6) / 1e6);
}
class Path2D {
  constructor() { this.commands = []; }
  moveTo(x, y) { this.commands.push(['M', x, y]); }
  bezierCurveTo(a, b, c, d, e, f) { this.commands.push(['C', a, b, c, d, e, f]); }
  closePath() { this.commands.push(['Z']); }
  points() {
    const out = [];
    for (const c of this.commands) for (let i = 1; i + 1 < c.length; i += 2) out.push([c[i], c[i + 1]]);
    return out;
  }
}

function makeContext(log) {
  let m = identity();
  let rect = null;
  const stack = [];
  const ctx = {
    globalAlpha: 1,
    fillStyle: '#000000',
    save() { stack.push({ m: m.slice(), alpha: ctx.globalAlpha, style: ctx.fillStyle }); },
    restore() { const s = stack.pop(); m = s.m; ctx.globalAlpha = s.alpha; ctx.fillStyle = s.style; },
    setTransform(a, b, c, d, e, f) { m = [a, b, c, d, e, f]; },
    translate(x, y) { m = multiply(m, [1, 0, 0, 1, x, y]); },
    scale(x, y) { m = multiply(m, [x, 0, 0, y, 0, 0]); },
    rotate(r) { const c = Math.cos(r); const s = Math.sin(r); m = multiply(m, [c, s, -s, c, 0, 0]); },
    clearRect(x, y, w, h) { log.push({ op: 'clear', rect: [x, y, w, h] }); },
    beginPath() { rect = null; },
    rect(x, y, w, h) { rect = [x, y, w, h]; },
    clip() {
      const [x, y, w, h] = rect;
      log.push({ op: 'clip', box: boxOf([apply(m, x, y), apply(m, x + w, y), apply(m, x + w, y + h), apply(m, x, y + h)]) });
    },
    fill(path, rule) {
      log.push({
        op: 'fill',
        style: ctx.fillStyle,
        alpha: ctx.globalAlpha,
        rule,
        subpaths: path.commands.filter((c) => c[0] === 'M').length,
        commands: path.commands,
        box: boxOf(path.points().map((p) => apply(m, p[0], p[1]))),
      });
    },
  };
  return ctx;
}

// ------------------------------------------------------------------ the page
function build(options = {}) {
  const {
    file = realText,
    reduced = false,
    hidden = false,
    dpr = 1,
    size = 100,
    path2d = true,
    context = true,
    observer = true,
    probe = 'fail',
    colors = { ink: 'rgb(250, 249, 245)', accent: 'rgb(217, 119, 87)' },
  } = options;
  let now = 0;
  let nextTimerId = 1;
  const timers = new Map();
  const state = { reloads: 0, probes: 0, probeMode: probe };
  const fetched = [];
  const log = [];
  const documentListeners = {};
  const windowListeners = {};
  const mediaHandlers = {};
  const media = { reduced, scheme: 'dark', forced: false };
  const swatch = { ink: colors.ink, accent: colors.accent };
  let resizeCallback = null;

  function element(extra = {}) {
    const set = new Set();
    return Object.assign({
      set,
      textContent: '',
      classList: {
        add(c) { set.add(c); },
        remove(c) { set.delete(c); },
        contains(c) { return set.has(c); },
        toggle(c, on) { if (on) set.add(c); else set.delete(c); },
      },
      addEventListener() {},
    }, extra);
  }
  const ctx = makeContext(log);
  const canvas = element({
    width: 300,
    height: 150,
    clientWidth: size,
    getContext(kind) { return kind === '2d' && context ? ctx : null; },
  });
  const els = {
    'retry-btn': element(),
    status: element(),
    'offline-title': element(),
    art: element(),
    'art-canvas': canvas,
    'swatch-ink': element({ role: 'ink' }),
    'swatch-accent': element({ role: 'accent' }),
  };

  const document = {
    hidden,
    visibilityState: hidden ? 'hidden' : 'visible',
    title: '',
    documentElement: { setAttribute() {}, lang: 'en' },
    addEventListener(type, handler) { (documentListeners[type] ||= []).push(handler); },
    getElementById(id) { return els[id] || null; },
  };
  const windowObject = {
    devicePixelRatio: dpr,
    addEventListener(type, handler) { (windowListeners[type] ||= []).push(handler); },
    location: { reload() { state.reloads += 1; } },
    matchMedia(query) {
      return {
        get matches() {
          if (/prefers-reduced-motion:\s*reduce/.test(query)) return media.reduced;
          if (/prefers-color-scheme:\s*light/.test(query)) return media.scheme === 'light';
          if (/prefers-color-scheme:\s*dark/.test(query)) return media.scheme === 'dark';
          if (/forced-colors:\s*active/.test(query)) return media.forced;
          return false;
        },
        addEventListener(type, handler) {
          if (type === 'change') (mediaHandlers[query] ||= []).push(handler);
        },
      };
    },
  };

  function answerFile() {
    if (file === 'status') {
      // A refusal whose body happens to be a Lottie: the status decides, not the body.
      return Promise.resolve({ ok: false, status: 503, json: () => Promise.resolve(flipbook(24)) });
    }
    if (file === 'reject') return Promise.reject(new TypeError('Failed to fetch'));
    if (file === 'badjson') {
      return Promise.resolve({ ok: true, status: 200, json: () => Promise.reject(new SyntaxError('bad json')) });
    }
    const text = typeof file === 'string' ? file : JSON.stringify(file);
    // A new object every time: the player keeps what it works out on the objects of the file.
    return Promise.resolve({ ok: true, status: 200, json: () => Promise.resolve(JSON.parse(text)) });
  }
  function fetchStub(url) {
    fetched.push(String(url));
    if (String(url) === ART_URL) return answerFile();
    state.probes += 1;
    if (state.probeMode === 'success') return Promise.resolve({ ok: true });
    return Promise.reject(new Error('offline'));
  }

  const sandbox = {
    AbortController, Error, Map, Promise, Set, TypeError,
    console: { debug() {}, error() {}, info() {}, log() {}, warn() {} },
    document,
    fetch: fetchStub,
    getComputedStyle(el) { return { color: el.role === 'ink' ? swatch.ink : swatch.accent }; },
    performance: { now() { return now; } },
    setTimeout(handler, delay) {
      const id = nextTimerId++;
      timers.set(id, { id, handler, delay, cleared: false });
      return id;
    },
    clearTimeout(id) {
      const timer = timers.get(id);
      if (timer) timer.cleared = true;
    },
    window: windowObject,
  };
  if (path2d) sandbox.Path2D = Path2D;
  if (observer) {
    sandbox.ResizeObserver = class {
      constructor(callback) { resizeCallback = callback; }
      observe() {}
    };
  }
  vm.createContext(sandbox);
  vm.runInContext(code, sandbox);

  const live = () => Array.from(timers.values()).filter((t) => !t.cleared);
  // The timer of the art waits at most one frame (and at least 8 ms). The other timers of the page
  // wait 0 ms (the probe when the tab comes back to the front) or 600 ms and more.
  const artTimers = () => live().filter((t) => t.delay >= 8 && t.delay < 100);
  const page = {
    els, canvas, log, state, fetched, media, swatch, documentListeners, windowListeners,
    get now() { return now; },
    advance(ms) { now += ms; },
    delays: () => live().map((t) => t.delay),
    artTimers,
    fire(delay) {
      const timer = live().find((t) => t.delay === delay);
      if (!timer) throw new Error('no timer with delay ' + delay + ': ' + JSON.stringify(live().map((t) => t.delay)));
      timers.delete(timer.id);
      timer.handler();
    },
    fireArt() {
      const found = artTimers();
      if (found.length !== 1) throw new Error('expected one timer of the art, got ' + found.length);
      timers.delete(found[0].id);
      found[0].handler();
    },
    // Move the clock to the middle of a frame of the first round (+ whole rounds) and let the timer fire.
    goTo(frame, rounds = 0) { now = (rounds * 24 + frame) * STEP + 1; page.fireArt(); },
    async settle() { for (let i = 0; i < 4; i += 1) await new Promise((r) => setImmediate(r)); },
    async flush() { for (let i = 0; i < 8; i += 1) await Promise.resolve(); },
    // Every paint: what was drawn between two clears.
    paints() {
      const out = [];
      for (const entry of log) {
        if (entry.op === 'clear') out.push({ clear: entry.rect, fills: [], clips: [] });
        else if (entry.op === 'fill') out[out.length - 1].fills.push(entry);
        else if (entry.op === 'clip') out[out.length - 1].clips.push(entry.box);
      }
      return out;
    },
    // In a flip-book the first corner of the square is the number of its frame.
    frames() { return page.paints().map((p) => (p.fills.length ? Math.round(p.fills[0].box[0] / (canvas.width / 100)) : null)); },
    setHidden(value) {
      document.hidden = value;
      document.visibilityState = value ? 'hidden' : 'visible';
      for (const handler of documentListeners.visibilitychange || []) handler();
    },
    mediaChange(query) { for (const handler of mediaHandlers[query] || []) handler(); },
    resize(clientWidth) {
      canvas.clientWidth = clientWidth;
      if (resizeCallback) resizeCallback();
      else for (const handler of windowListeners.resize || []) handler();
    },
  };
  return page;
}

(async () => {
  __CASE__
})().catch((error) => {
  console.error(error && error.stack ? error.stack : error);
  process.exit(1);
});
"""


def _run(case_js: str) -> dict:
    script = (
        HARNESS.replace("__CODE__", json.dumps(_offline_script()))
        .replace("__LOTTIE__", json.dumps(str(LOTTIE)))
        .replace("__CASE__", textwrap.dedent(case_js))
    )
    return json.loads(_run_node(script))


# --------------------------------------------------------------------------- the clock


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestTheClockPicksTheFrame(unittest.TestCase):
    def test_the_page_asks_for_the_file_and_shows_the_canvas_once_it_can_draw(
        self,
    ) -> None:
        out = _run(
            """
            const page = build({ file: flipbook(24) });
            const before = { art: Array.from(page.els.art.set), fetched: page.fetched.slice() };
            await page.settle();
            process.stdout.write(JSON.stringify({
              before,
              art: Array.from(page.els.art.set),
              fetched: page.fetched,
              size: [page.canvas.width, page.canvas.height],
              frames: page.frames(),
              timers: page.delays().sort((a, b) => a - b).map((d) => Math.round(d)),
            }));
            """
        )
        self.assertEqual(
            out["before"], {"art": [], "fetched": ["/static/lottie/overview.json"]}
        )
        self.assertEqual(out["art"], ["is-ready"])
        self.assertEqual(out["fetched"], ["/static/lottie/overview.json"])
        self.assertEqual(out["size"], [100, 100])
        self.assertEqual(out["frames"], [0])
        # The timer of the art (one frame, 83 ms) and the probe of the page (5 s).
        self.assertEqual(out["timers"], [83, 5000])

    def test_the_frame_is_the_one_the_clock_is_in_and_a_stall_is_not_caught_up(
        self,
    ) -> None:
        out = _run(
            """
            const page = build({ file: flipbook(24) });
            await page.settle();
            page.advance(5 * STEP + 3);
            page.fireArt();
            const next = page.artTimers()[0].delay;
            // The timer fires early, in the same frame: nothing is drawn again.
            page.advance(20);
            page.fireArt();
            // A stall of ten frames: one jump, no frames drawn in between.
            page.advance(10 * STEP);
            page.fireArt();
            // Past the end of the round: back at the start.
            page.advance(20 * STEP);
            page.fireArt();
            process.stdout.write(JSON.stringify({ frames: page.frames(), next }));
            """
        )
        self.assertEqual(out["frames"], [0, 5, 15, 11])
        # The next timer waits for the start of frame 6, not a whole frame.
        self.assertAlmostEqual(
            out["next"], 6 * (1000 / 12) - (5 * (1000 / 12) + 3), places=6
        )

    def test_a_frame_is_drawn_clean_and_only_the_layers_alive_in_it_are_drawn(
        self,
    ) -> None:
        out = _run(
            """
            const page = build({ file: flipbook(24) });
            await page.settle();
            page.goTo(9);
            const paints = page.paints();
            process.stdout.write(JSON.stringify({
              clears: paints.map((p) => p.clear),
              fills: paints.map((p) => p.fills.length),
            }));
            """
        )
        self.assertEqual(out["clears"], [[0, 0, 100, 100]] * 2)
        self.assertEqual(out["fills"], [1, 1])

    def test_the_last_twelve_frames_fade_out_and_the_rest_are_opaque(self) -> None:
        out = _run(
            """
            const page = build({ file: flipbook(24) });
            await page.settle();
            const alpha = {};
            for (const frame of [1, 11, 12, 13, 18, 23]) {
              page.goTo(frame);
              alpha[frame] = page.paints().slice(-1)[0].fills[0].alpha;
            }
            process.stdout.write(JSON.stringify(alpha));
            """
        )
        self.assertEqual(out["1"], 1)
        self.assertEqual(out["11"], 1)
        self.assertEqual(out["12"], 1, "twelve frames left: still opaque")
        self.assertAlmostEqual(out["13"], 11 / 12, places=9)
        self.assertAlmostEqual(out["18"], 6 / 12, places=9)
        self.assertAlmostEqual(out["23"], 1 / 12, places=9)


# --------------------------------------------------------------------------- the subset of Lottie


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestWhatTheFileSays(unittest.TestCase):
    def _draw(self, file_js: str, frame: int = 0, **options: object) -> dict:
        extra = "".join(f", {key}: {value}" for key, value in options.items())
        return _run(
            f"""
            const page = build({{ file: {file_js}{extra} }});
            await page.settle();
            page.goTo({frame});
            const painted = page.paints();
            process.stdout.write(JSON.stringify({{
              fills: painted[painted.length - 1].fills,
              clips: painted[painted.length - 1].clips,
              art: Array.from(page.els.art.set),
            }}));
            """
        )

    def test_a_layer_is_drawn_only_while_it_lives(self) -> None:
        # [ip, op): a layer from frame 2 to frame 4 lives in 2 and 3.
        file = "lottie([layer(2, 4, [group([shapeItem(square(0, 0, 1)), fillItem([1, 0, 0, 1])])])])"
        drawn = [len(self._draw(file, frame)["fills"]) for frame in (0, 1, 2, 3, 4, 5)]
        self.assertEqual(drawn, [0, 0, 1, 1, 0, 0])

    def test_position_anchor_scale_and_rotation_apply_in_the_order_of_after_effects(
        self,
    ) -> None:
        # M = translate(p) · rotate(r) · scale(s) · translate(-a). The anchor lands on the position.
        file = """lottie([layer(0, 24, [group([
          shapeItem(square(10, 10, 10)), fillItem([1, 0, 0, 1])
        ])], { ks: {
          p: { a: 0, k: [100, 50, 0] }, a: { a: 0, k: [10, 10, 0] },
          s: { a: 0, k: [200, 100, 100] }, r: { a: 0, k: 90 },
        } })], { w: 200, h: 200 })"""
        fill = self._draw(file, size=200)["fills"][0]
        # The corner (10, 10) is the anchor: (100, 50). The corner (20, 10) is 10 to the right of it:
        # twice as long, then turned a quarter: 20 down. The box of the four corners:
        self.assertEqual(fill["box"], [90, 50, 100, 70])

    def test_opacity_multiplies_from_the_layer_down_to_the_fill(self) -> None:
        # Layer 50 %, the transform of the group 50 %, the fill 50 %: an eighth.
        file = """lottie([layer(0, 24, [group([
          shapeItem(square(0, 0, 1)), fillItem([1, 0, 0, 1], { o: { a: 0, k: 50 } }),
        ], {}, { o: { a: 0, k: 50 } })], { ks: { o: { a: 0, k: 50 } } })])"""
        self.assertAlmostEqual(self._draw(file)["fills"][0]["alpha"], 0.125, places=9)

    def test_the_alpha_of_the_colour_counts_too(self) -> None:
        file = "lottie([layer(0, 24, [group([shapeItem(square(0, 0, 1)), fillItem([1, 0, 0, 0.5])])])])"
        self.assertAlmostEqual(self._draw(file)["fills"][0]["alpha"], 0.5, places=9)

    def test_a_precomposition_clips_to_its_size_and_runs_on_its_own_time(self) -> None:
        # The layer starts at 10 and runs at half speed: inner time = (t - 10) / 2.
        # The inner layer lives in [2, 3) of the inner time: outer times 14 and 15.
        file = """lottie([
          { ty: 0, refId: 'inner', ip: 0, op: 24, st: 10, sr: 2, w: 50, h: 40, ks: {} },
        ], { assets: [{ id: 'inner', layers: [
          layer(2, 3, [group([shapeItem(square(0, 0, 10)), fillItem([1, 0, 0, 1])])]),
        ] }] })"""
        drawn = {frame: self._draw(file, frame) for frame in (12, 13, 14, 15, 16)}
        self.assertEqual(
            {frame: len(result["fills"]) for frame, result in drawn.items()},
            {12: 0, 13: 0, 14: 1, 15: 1, 16: 0},
        )
        self.assertEqual(drawn[14]["clips"], [[0, 0, 50, 40]])

    def test_layers_are_drawn_from_the_back_to_the_front(self) -> None:
        # The first layer of the list is the front one: it is drawn last.
        file = """lottie([
          layer(0, 24, [group([shapeItem(square(0, 0, 1)), fillItem([1, 0, 0, 1])])]),
          layer(0, 24, [group([shapeItem(square(0, 0, 1)), fillItem([0, 0, 1, 1])])]),
        ])"""
        styles = [fill["style"] for fill in self._draw(file)["fills"]]
        self.assertEqual(styles, ["rgb(0,0,255)", "rgb(255,0,0)"])

    def test_a_fill_paints_every_path_before_it_and_the_last_fill_is_drawn_first(
        self,
    ) -> None:
        # [path, path, fill red, path, fill blue]: red has two paths, blue has all three.
        file = """lottie([layer(0, 24, [group([
          shapeItem(square(0, 0, 1)), shapeItem(square(2, 0, 1)), fillItem([1, 0, 0, 1]),
          shapeItem(square(4, 0, 1)), fillItem([0, 0, 1, 1]),
        ])])])"""
        fills = self._draw(file)["fills"]
        self.assertEqual(
            [(fill["style"], fill["subpaths"]) for fill in fills],
            [("rgb(0,0,255)", 3), ("rgb(255,0,0)", 2)],
        )

    def test_the_rule_of_the_fill_is_nonzero_unless_the_file_says_even_odd(
        self,
    ) -> None:
        file = """lottie([layer(0, 24, [
          group([shapeItem(square(0, 0, 1)), fillItem([1, 0, 0, 1])]),
          group([shapeItem(square(2, 0, 1)), fillItem([0, 0, 1, 1], { r: 2 })]),
        ])])"""
        self.assertEqual(
            sorted(fill["rule"] for fill in self._draw(file)["fills"]),
            ["evenodd", "nonzero"],
        )

    def test_hidden_layers_groups_paths_and_fills_are_not_drawn(self) -> None:
        file = """lottie([
          layer(0, 24, [group([shapeItem(square(0, 0, 1)), fillItem([1, 0, 0, 1])])], { hd: true }),
          layer(0, 24, [
            group([shapeItem(square(2, 0, 1)), fillItem([1, 0, 0, 1])], { hd: true }),
            group([
              shapeItem(square(4, 0, 1)), shapeItem(square(6, 0, 1), { hd: true }),
              fillItem([0, 0, 1, 1]), fillItem([0, 1, 0, 1], { hd: true }),
            ]),
          ]),
        ])"""
        fills = self._draw(file)["fills"]
        self.assertEqual(
            [(fill["style"], fill["subpaths"]) for fill in fills], [("rgb(0,0,255)", 1)]
        )

    def test_a_path_becomes_cubic_curves_from_its_vertices_and_tangents(self) -> None:
        # The tangents are relative to their vertex. A closed path ends with the curve back to the start.
        file = """lottie([layer(0, 24, [group([
          shapeItem({ c: false, v: [[0, 0], [10, 0]], o: [[1, 2], [0, 0]], i: [[0, 0], [3, 4]] }),
          shapeItem({ c: true, v: [[0, 0], [10, 0]], o: [[1, 2], [5, 6]], i: [[7, 8], [3, 4]] }),
          fillItem([1, 0, 0, 1]),
        ])])])"""
        commands = self._draw(file)["fills"][0]["commands"]
        self.assertEqual(
            commands,
            [
                ["M", 0, 0],
                ["C", 1, 2, 13, 4, 10, 0],
                ["M", 0, 0],
                ["C", 1, 2, 13, 4, 10, 0],
                ["C", 15, 6, 7, 8, 0, 0],
                ["Z"],
            ],
        )

    def test_the_two_colours_of_the_file_become_the_colours_of_the_page(self) -> None:
        file = """lottie([layer(0, 24, [
          group([shapeItem(square(0, 0, 1)), fillItem(INK)]),
          group([shapeItem(square(2, 0, 1)), fillItem(ACCENT)]),
          group([shapeItem(square(4, 0, 1)), fillItem([0, 1, 0, 1])]),
        ])])"""
        out = _run(
            f"""
            const page = build({{
              file: {file},
              colors: {{ ink: 'rgb(1, 2, 3)', accent: 'rgb(4, 5, 6)' }},
            }});
            await page.settle();
            page.goTo(0);
            const painted = page.paints();
            process.stdout.write(JSON.stringify(
              painted[painted.length - 1].fills.map((f) => f.style)
            ));
            """
        )
        # Groups are drawn from the last to the first.
        self.assertEqual(out, ["rgb(0,255,0)", "rgb(4, 5, 6)", "rgb(1, 2, 3)"])


# --------------------------------------------------------------------------- the file the repo ships


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestTheShippedFile(unittest.TestCase):
    def test_every_frame_draws_what_the_file_has_alive_in_it_back_to_front(
        self,
    ) -> None:
        out = _run(
            """
            const data = JSON.parse(realText);
            const comps = {};
            for (const asset of data.assets) comps[asset.id] = asset.layers;
            // What the file says is drawn at a frame: the colour of each fill, back to front.
            function expected(frame) {
              const colours = [];
              (function walk(list, time) {
                for (let i = list.length - 1; i >= 0; i -= 1) {
                  const l = list[i];
                  if (l.hd || time < l.ip || time >= l.op) continue;
                  if (l.ty === 0) { walk(comps[l.refId], (time - l.st) / l.sr); continue; }
                  for (let g = l.shapes.length - 1; g >= 0; g -= 1) {
                    const grp = l.shapes[g];
                    if (grp.ty !== 'gr' || grp.hd) continue;
                    const fills = grp.it.filter((item) => item.ty === 'fl' && !item.hd);
                    for (let f = fills.length - 1; f >= 0; f -= 1) {
                      colours.push(fills[f].c.k.slice(0, 3).map((v) => Math.round(v * 255).toString(16).padStart(2, '0')).join(''));
                    }
                  }
                }
              })(data.layers, frame);
              return colours;
            }
            const page = build({ size: 400, dpr: 1, colors: { ink: 'INK', accent: 'ACCENT' } });
            await page.settle();
            const wrong = [];
            let total = 0;
            const union = [Infinity, Infinity, -Infinity, -Infinity];
            const words = { '131314': 'INK', 'd97757': 'ACCENT' };
            for (let frame = 0; frame < 240; frame += 1) {
              if (frame > 0) page.goTo(frame);
              const painted = page.paints().slice(-1)[0];
              const want = expected(frame).map((c) => words[c] || c);
              const got = painted.fills.map((f) => f.style);
              total += got.length;
              if (JSON.stringify(want) !== JSON.stringify(got)) wrong.push(frame);
              for (const f of painted.fills) {
                union[0] = Math.min(union[0], f.box[0]); union[1] = Math.min(union[1], f.box[1]);
                union[2] = Math.max(union[2], f.box[2]); union[3] = Math.max(union[3], f.box[3]);
              }
            }
            process.stdout.write(JSON.stringify({
              wrong, total, frames: page.paints().length, union: union.map((v) => Math.round(v)),
              art: Array.from(page.els.art.set),
            }));
            """
        )
        self.assertEqual(
            out["wrong"], [], "frames that draw other fills than the file has"
        )
        self.assertEqual(out["frames"], 240, "one paint per frame")
        self.assertGreater(out["total"], 500)
        self.assertEqual(out["art"], ["is-ready"])
        # Nothing is drawn outside the canvas, and the picture uses most of it.
        x0, y0, x1, y1 = out["union"]
        self.assertGreaterEqual(min(x0, y0), 0)
        self.assertLessEqual(max(x1, y1), 400)
        self.assertGreater(x1 - x0, 300)
        self.assertGreater(y1 - y0, 300)

    def test_the_opening_frames_are_empty_and_the_last_frame_is_faded(self) -> None:
        out = _run(
            """
            const page = build({ size: 400 });
            await page.settle();
            const fills = (frame) => { if (frame) page.goTo(frame); return page.paints().slice(-1)[0].fills; };
            const first = fills(0).length;
            const middle = fills(120);
            const end = fills(239);
            process.stdout.write(JSON.stringify({
              first,
              middleOpaque: middle.every((f) => f.alpha === 1),
              middleColours: Array.from(new Set(middle.map((f) => f.style))).sort(),
              endAlpha: Array.from(new Set(end.map((f) => f.alpha))),
              endCount: end.length,
            }));
            """
        )
        self.assertEqual(out["first"], 0, "the animation starts from an empty page")
        self.assertTrue(out["middleOpaque"])
        self.assertEqual(
            out["middleColours"], ["rgb(217, 119, 87)", "rgb(250, 249, 245)"]
        )
        self.assertGreater(out["endCount"], 0)
        self.assertEqual(len(out["endAlpha"]), 1)
        self.assertAlmostEqual(out["endAlpha"][0], 1 / 12, places=9)


# --------------------------------------------------------------------------- motion preferences and the tab


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestReducedMotion(unittest.TestCase):
    def test_reduced_motion_draws_the_last_frame_once_and_sets_no_timer(self) -> None:
        out = _run(
            """
            const page = build({ file: flipbook(24), reduced: true });
            await page.settle();
            const last = page.paints().slice(-1)[0];
            process.stdout.write(JSON.stringify({
              frames: page.frames(),
              alpha: last.fills[0].alpha,
              art: Array.from(page.els.art.set),
              timers: page.delays(),
              artTimers: page.artTimers().length,
            }));
            """
        )
        self.assertEqual(
            out["frames"], [23], "the last frame is the one with the whole picture"
        )
        self.assertEqual(out["alpha"], 1, "and it is not faded")
        self.assertEqual(out["art"], ["is-ready"])
        self.assertEqual(out["timers"], [5000], "only the probe of the page")
        self.assertEqual(out["artTimers"], 0)

    def test_the_animation_starts_when_the_preference_turns_off_and_stops_when_it_turns_on(
        self,
    ) -> None:
        out = _run(
            """
            const query = '(prefers-reduced-motion: reduce)';
            const page = build({ file: flipbook(24), reduced: true });
            await page.settle();
            page.media.reduced = false;
            page.mediaChange(query);
            const playing = { timers: page.artTimers().length, frames: page.frames() };
            // It goes on from the frame it stood on: 23 is the last, the next one is 0.
            page.advance(STEP);
            page.fireArt();
            const afterOne = page.frames();
            page.media.reduced = true;
            page.mediaChange(query);
            process.stdout.write(JSON.stringify({
              playing, afterOne, stopped: page.artTimers().length, frames: page.frames(),
            }));
            """
        )
        self.assertEqual(out["playing"]["timers"], 1)
        self.assertEqual(out["afterOne"][-1], 0)
        self.assertEqual(out["stopped"], 0)
        self.assertEqual(out["frames"][-1], 23, "settles on the last frame")


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestTheTab(unittest.TestCase):
    def test_a_tab_that_opens_in_the_background_draws_when_it_comes_to_the_front(
        self,
    ) -> None:
        out = _run(
            """
            const page = build({ file: flipbook(24), hidden: true });
            await page.settle();
            const hiddenOpen = {
              frames: page.frames(), timers: page.artTimers().length, art: Array.from(page.els.art.set),
            };
            page.advance(50 * STEP);
            page.setHidden(false);
            process.stdout.write(JSON.stringify({
              hiddenOpen, frames: page.frames(), timers: page.artTimers().length,
            }));
            """
        )
        self.assertEqual(
            out["hiddenOpen"], {"frames": [], "timers": 0, "art": ["is-ready"]}
        )
        self.assertEqual(out["frames"], [0], "it starts at the start, not 50 frames in")
        self.assertEqual(out["timers"], 1)

    def test_a_hidden_tab_stops_and_goes_on_from_the_frame_it_stood_on(self) -> None:
        out = _run(
            """
            const page = build({ file: flipbook(24) });
            await page.settle();
            page.goTo(7);
            page.setHidden(true);
            const whileHidden = page.artTimers().length;
            const probeKept = page.delays();
            page.advance(10000);
            page.setHidden(false);
            const back = { frames: page.frames(), timers: page.artTimers().length };
            page.advance(STEP);
            page.fireArt();
            process.stdout.write(JSON.stringify({
              whileHidden, probeKept, back, frames: page.frames(),
            }));
            """
        )
        self.assertEqual(out["whileHidden"], 0)
        self.assertIn(5000, out["probeKept"], "the probe goes on in a hidden tab")
        self.assertEqual(
            out["back"]["frames"][-1], 7, "no new frame at the moment of the return"
        )
        self.assertEqual(out["back"]["timers"], 1)
        self.assertEqual(
            out["frames"][-1],
            8,
            "ten seconds in the background did not skip the animation",
        )


# --------------------------------------------------------------------------- size of the canvas


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestTheCanvasSize(unittest.TestCase):
    def test_the_canvas_has_one_pixel_per_screen_pixel_up_to_two(self) -> None:
        out = _run(
            """
            const sizes = {};
            for (const [name, dpr, size] of [['one', 1, 320], ['two', 2, 320], ['three', 3, 320], ['odd', 1.5, 321]]) {
              const page = build({ file: flipbook(24), dpr, size });
              await page.settle();
              sizes[name] = [page.canvas.width, page.canvas.height];
            }
            process.stdout.write(JSON.stringify(sizes));
            """
        )
        self.assertEqual(
            out,
            {
                "one": [320, 320],
                "two": [640, 640],
                "three": [640, 640],
                "odd": [482, 482],
            },
        )

    def test_the_picture_is_scaled_to_the_canvas(self) -> None:
        out = _run(
            """
            const page = build({ file: flipbook(24), dpr: 2, size: 200 });
            await page.settle();
            process.stdout.write(JSON.stringify(page.paints()[0].fills[0].box));
            """
        )
        # The file is 100 wide, the canvas 400 px: a square of 1 is 4 px.
        self.assertEqual(out, [0, 0, 4, 4])

    def test_a_new_size_redraws_the_same_frame_and_the_same_size_does_not(self) -> None:
        for observer in ("true", "false"):
            with self.subTest(resize_observer=observer):
                out = _run(
                    f"""
                    const page = build({{ file: flipbook(24), dpr: 2, size: 100, observer: {observer} }});
                    await page.settle();
                    page.goTo(3);
                    page.resize(200);
                    const larger = {{ size: page.canvas.width, paints: page.paints().length }};
                    page.resize(200);
                    const again = page.paints().length;
                    const last = page.paints().slice(-1)[0].fills[0].box;
                    process.stdout.write(JSON.stringify({{ larger, again, last }}));
                    """
                )
                self.assertEqual(out["larger"], {"size": 400, "paints": 3})
                self.assertEqual(out["again"], 3, "the same size is not drawn again")
                # Frame 3 at 400 px: the square of 1 is 4 px, so the box is [12, 0, 16, 4].
                self.assertEqual(out["last"], [12, 0, 16, 4])

    def test_a_canvas_without_a_size_yet_does_not_break_the_page(self) -> None:
        out = _run(
            """
            const page = build({ file: flipbook(24), size: 0 });
            await page.settle();
            const first = { art: Array.from(page.els.art.set), size: [page.canvas.width, page.canvas.height] };
            page.resize(100);
            process.stdout.write(JSON.stringify({
              first, art: Array.from(page.els.art.set), size: [page.canvas.width, page.canvas.height],
            }));
            """
        )
        self.assertEqual(out["first"], {"art": ["is-ready"], "size": [300, 150]})
        self.assertEqual(out["art"], ["is-ready"])
        self.assertEqual(out["size"], [100, 100])


# --------------------------------------------------------------------------- colours


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestTheColoursFollowThePage(unittest.TestCase):
    def test_a_change_of_theme_or_forced_colours_redraws_the_frame_in_the_new_colours(
        self,
    ) -> None:
        for query in ("(prefers-color-scheme: dark)", "(forced-colors: active)"):
            with self.subTest(query=query):
                out = _run(
                    f"""
                    const file = lottie([layer(0, 24, [
                      group([shapeItem(square(0, 0, 1)), fillItem(INK)]),
                      group([shapeItem(square(2, 0, 1)), fillItem(ACCENT)]),
                    ])]);
                    const page = build({{ file, colors: {{ ink: 'ink-1', accent: 'accent-1' }} }});
                    await page.settle();
                    const before = page.paints().slice(-1)[0].fills.map((f) => f.style);
                    page.swatch.ink = 'ink-2';
                    page.swatch.accent = 'accent-2';
                    page.mediaChange({json.dumps(query)});
                    const painted = page.paints();
                    process.stdout.write(JSON.stringify({{
                      before, after: painted.slice(-1)[0].fills.map((f) => f.style), paints: painted.length,
                    }}));
                    """
                )
                self.assertEqual(out["before"], ["accent-1", "ink-1"])
                self.assertEqual(out["after"], ["accent-2", "ink-2"])
                self.assertEqual(out["paints"], 2, "one repaint, at once")


# --------------------------------------------------------------------------- failure


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestWhenTheArtCannotBeDrawn(unittest.TestCase):
    def _failed(self, **options: str) -> dict:
        extra = ", ".join(f"{key}: {value}" for key, value in options.items())
        return _run(
            f"""
            const page = build({{ {extra} }});
            await page.settle();
            process.stdout.write(JSON.stringify({{
              art: Array.from(page.els.art.set).sort(),
              fetched: page.fetched,
              paints: page.paints().length,
              artTimers: page.artTimers().length,
              probe: page.delays().includes(5000),
            }}));
            """
        )

    def _assert_failed(self, out: dict) -> None:
        self.assertEqual(out["art"], ["is-failed"], "the still picture takes over")
        self.assertEqual(out["artTimers"], 0)
        self.assertTrue(out["probe"], "the probe of the page goes on")

    def test_a_file_that_the_server_refuses(self) -> None:
        out = self._failed(file="'status'")
        self._assert_failed(out)
        self.assertEqual(out["paints"], 0)

    def test_a_file_that_cannot_be_fetched_at_all(self) -> None:
        # Offline, and the file is not in the cache either.
        self._assert_failed(self._failed(file="'reject'"))

    def test_a_file_that_is_not_json(self) -> None:
        self._assert_failed(self._failed(file="'badjson'"))

    def test_a_json_file_that_is_not_a_lottie(self) -> None:
        for name, file in {
            "no layers": "{ w: 100, h: 100, fr: 12, ip: 0, op: 24 }",
            "no size": "lottie([], { w: 0 })",
            "no frame rate": "lottie([], { fr: 0 })",
            "no frames": "lottie([], { op: 0 })",
            "less than one frame": "lottie([], { op: 0.4 })",
            "not an object": "'[]'",
        }.items():
            with self.subTest(case=name):
                out = self._failed(file=file)
                self._assert_failed(out)
                self.assertEqual(out["paints"], 0)

    def test_a_browser_without_path2d_asks_for_nothing(self) -> None:
        out = self._failed(path2d="false")
        self._assert_failed(out)
        self.assertEqual(out["fetched"], [])

    def test_a_canvas_without_a_2d_context_asks_for_nothing(self) -> None:
        out = self._failed(context="false")
        self._assert_failed(out)
        self.assertEqual(out["fetched"], [])

    def test_a_property_that_moves_is_not_in_the_subset_and_stops_the_art(self) -> None:
        file = """lottie([layer(0, 24, [group([
          shapeItem(square(0, 0, 1)), fillItem([1, 0, 0, 1], { o: { a: 1, k: [] } }),
        ])])])"""
        out = self._failed(file=file)
        self._assert_failed(out)

    def test_a_failure_later_on_stops_the_timer_and_shows_the_still_picture(
        self,
    ) -> None:
        out = _run(
            """
            const page = build({ file: flipbook(24) });
            await page.settle();
            const ok = Array.from(page.els.art.set);
            // The next draw throws (a lost context does that).
            const original = page.log.push;
            page.log.push = function () { throw new Error('canvas lost'); };
            page.goTo(4);
            page.log.push = original;
            process.stdout.write(JSON.stringify({
              ok, art: Array.from(page.els.art.set).sort(), artTimers: page.artTimers().length,
              probe: page.delays().includes(5000),
            }));
            """
        )
        self.assertEqual(out["ok"], ["is-ready"])
        self.assertEqual(out["art"], ["is-failed"])
        self.assertEqual(out["artTimers"], 0)
        self.assertTrue(out["probe"])


# --------------------------------------------------------------------------- the probe


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestTheProbeIsNotTheArtsBusiness(unittest.TestCase):
    def test_the_probe_is_set_before_the_art_asks_for_its_file(self) -> None:
        out = _run(
            """
            const page = build({ file: flipbook(24) });
            process.stdout.write(JSON.stringify({
              delays: page.delays(), fetched: page.fetched,
            }));
            """
        )
        self.assertEqual(out["delays"], [5000])
        self.assertEqual(out["fetched"], ["/static/lottie/overview.json"])

    def test_the_service_coming_back_reloads_the_page_while_the_art_plays(self) -> None:
        for file in ("flipbook(24)", "'status'"):
            with self.subTest(file=file):
                out = _run(
                    f"""
                    const page = build({{ file: {file}, probe: 'success' }});
                    await page.settle();
                    page.fire(5000);
                    await page.flush();
                    const back = {{
                      status: page.els.status.textContent,
                      online: page.els.status.set.has('is-online'),
                      reloads: page.state.reloads,
                      timers: page.delays().filter((d) => d >= 100),
                    }};
                    page.fire(600);
                    process.stdout.write(JSON.stringify({{ back, reloads: page.state.reloads }}));
                    """
                )
                self.assertEqual(
                    out["back"]["status"], "The service is back. Reloading…"
                )
                self.assertTrue(out["back"]["online"])
                self.assertEqual(out["back"]["reloads"], 0, "the reload waits 600 ms")
                self.assertEqual(out["back"]["timers"], [600])
                self.assertEqual(out["reloads"], 1)

    def test_a_failed_probe_leaves_the_art_as_it_is(self) -> None:
        out = _run(
            """
            const page = build({ file: flipbook(24) });
            await page.settle();
            page.fire(5000);
            await page.flush();
            process.stdout.write(JSON.stringify({
              art: Array.from(page.els.art.set),
              status: page.els.status.textContent,
              reloads: page.state.reloads,
              artTimers: page.artTimers().length,
              next: page.delays().filter((d) => d >= 100),
            }));
            """
        )
        self.assertEqual(out["art"], ["is-ready"])
        self.assertEqual(out["status"], "")
        self.assertEqual(out["reloads"], 0)
        self.assertEqual(out["artTimers"], 1)
        self.assertEqual(out["next"], [5000])


if __name__ == "__main__":
    unittest.main()
