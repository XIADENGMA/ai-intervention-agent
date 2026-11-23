"""The "Service stopped" card is a state of the page, and the page leaves it when the service is back.

Report: stop the service from the page, leave the tab open, let the agent ask again. The question
shows up in the same tab (the page polls), but once it is answered the tab says "Service stopped"
again, as if the service were still down. The card was written one way (title, hint, check mark,
no buttons, no animation) and nothing put the waiting page back.

The real ``app.js`` and ``multi_task.js`` run in one Node ``vm`` with a small DOM, a fake clock and a
scripted ``fetch``. There is no jsdom in this repo, and the page is stubbed only where the test does
not look (tabs, task details, notifications); everything that decides what the page shows is real.
"""

from __future__ import annotations

import json
import re
import unittest
from pathlib import Path

import pytest

from tests.test_app_toast_runtime_r452 import _node_available, _run_node

REPO_ROOT = Path(__file__).resolve().parent.parent
STATIC_JS = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "js"
APP_JS = STATIC_JS / "app.js"
MULTI_TASK_JS = STATIC_JS / "multi_task.js"

pytestmark = pytest.mark.skipif(
    not _node_available(), reason="node runtime unavailable"
)

HARNESS = r"""
const fs = require('fs');
const vm = require('vm');
const APP = fs.readFileSync(__APP_JS__, 'utf8');
const MULTI = fs.readFileSync(__MULTI_TASK_JS__, 'utf8');

const flush = () => new Promise((resolve) => setImmediate(resolve));
const settle = async () => { for (let i = 0; i < 6; i += 1) await flush(); };

// ---- a clock the page reads, and timers that only run when the test says so ----
const clock = { now: 1700000000000 };
class FakeDate extends Date {
  constructor(...args) {
    if (args.length === 0) super(clock.now); else super(...args);
  }
  static now() { return clock.now; }
}
const timers = [];
let timerSeq = 0;
function addTimer(fn, delay, interval) {
  timerSeq += 1;
  timers.push({ id: timerSeq, fn, delay: delay || 0, at: clock.now + (delay || 0), interval, cleared: false });
  return timerSeq;
}
function clearTimer(id) {
  const timer = timers.find((entry) => entry.id === id);
  if (timer) timer.cleared = true;
}
// Moves the clock and runs what came due, in order, awaiting the promises each timer started.
async function advance(ms) {
  const until = clock.now + ms;
  for (;;) {
    const due = timers
      .filter((timer) => !timer.cleared && timer.at <= until)
      .sort((a, b) => a.at - b.at || a.id - b.id)[0];
    if (!due) break;
    clock.now = Math.max(clock.now, due.at);
    if (due.interval) due.at = clock.now + Math.max(due.delay, 1); else due.cleared = true;
    due.fn();
    await settle();
  }
  clock.now = until;
  await settle();
}

// ---- a DOM that is just enough: a tree, ids, classes, attributes and a few selectors ----
const allElements = [];
function matchesCompound(el, compound) {
  if (!compound) return false;
  if (/[:>+~*]/.test(compound)) return false;
  const re = /(#[\w-]+|\.[\w-]+|\[[^\]]+\]|^[a-zA-Z][\w-]*)/g;
  const parts = compound.match(re) || [];
  if (parts.join('') !== compound) return false;
  return parts.every((part) => {
    if (part[0] === '#') return el.id === part.slice(1);
    if (part[0] === '.') return String(el.className || '').split(/\s+/).includes(part.slice(1));
    if (part[0] === '[') {
      const m = /^\[([\w-]+)(?:="([^"]*)")?\]$/.exec(part);
      if (!m) return false;
      const value = el.getAttribute(m[1]);
      return m[2] === undefined ? value !== null : value === m[2];
    }
    return el.tagName === part.toUpperCase();
  });
}
function queryAll(root, selector) {
  const steps = String(selector).trim().split(/\s+/);
  const found = [];
  (function visit(node, ancestors) {
    for (const child of node.children) {
      const chain = ancestors.concat([child]);
      if (matchesCompound(child, steps[steps.length - 1])) {
        let cursor = steps.length - 2;
        for (let i = chain.length - 2; i >= 0 && cursor >= 0; i -= 1) {
          if (matchesCompound(chain[i], steps[cursor])) cursor -= 1;
        }
        if (cursor < 0) found.push(child);
      }
      visit(child, chain);
    }
  })(root, []);
  return found;
}
function makeElement(tag, id) {
  const el = {
    tagName: String(tag).toUpperCase(), id: id || '', children: [], parentNode: null,
    attrs: {}, style: {}, dataset: {}, className: '', _text: '', offsetWidth: 120, offsetHeight: 120,
    disabled: false, value: '',
    appendChild(child) {
      if (child.parentNode) child.parentNode.removeChild(child);
      child.parentNode = this; this.children.push(child); return child;
    },
    removeChild(child) {
      const i = this.children.indexOf(child);
      if (i >= 0) { this.children.splice(i, 1); child.parentNode = null; }
      return child;
    },
    remove() { if (this.parentNode) this.parentNode.removeChild(this); },
    contains(node) { return node === this || this.children.some((c) => c.contains(node)); },
    setAttribute(name, value) {
      this.attrs[name] = String(value);
      if (name === 'id') this.id = String(value);
      if (name === 'class') this.className = String(value);
    },
    getAttribute(name) { return Object.prototype.hasOwnProperty.call(this.attrs, name) ? this.attrs[name] : null; },
    removeAttribute(name) { delete this.attrs[name]; },
    addEventListener() {}, removeEventListener() {},
    querySelector(selector) { return queryAll(this, selector)[0] || null; },
    querySelectorAll(selector) { return queryAll(this, selector); },
    closest() { return null; },
    focus() {},
  };
  el.classList = {
    add(...names) { const set = new Set(String(el.className).split(/\s+/).filter(Boolean)); names.forEach((n) => set.add(n)); el.className = [...set].join(' '); },
    remove(...names) { el.className = String(el.className).split(/\s+/).filter((n) => n && !names.includes(n)).join(' '); },
    contains(name) { return String(el.className).split(/\s+/).includes(name); },
    toggle(name, force) { const on = force === undefined ? !this.contains(name) : force; if (on) this.add(name); else this.remove(name); return on; },
  };
  Object.defineProperty(el, 'textContent', {
    get() { return this._text; },
    set(value) {
      this._text = String(value);
      this.children.forEach((c) => { c.parentNode = null; });
      this.children = [];
    },
  });
  Object.defineProperty(el, 'innerHTML', {
    get() { return this._html || ''; },
    set(value) {
      this.textContent = '';
      this._html = String(value);
      if (this._html.includes('<svg')) {
        const svg = makeElement('svg');
        svg.setAttribute('data-test', 'closed-check');
        this.appendChild(svg);
      }
    },
  });
  Object.defineProperty(el, 'isConnected', { get() { return body.contains(this); } });
  allElements.push(el);
  return el;
}
const body = makeElement('body');
const head = makeElement('head');
const documentElement = makeElement('html');
function find(id) {
  let found = null;
  (function visit(node) {
    if (found) return;
    for (const child of node.children) { if (child.id === id) { found = child; return; } visit(child); }
  })(body);
  return found;
}

// ---- the page, as the template has it: the waiting card and the question area ----
function add(parent, tag, id, className, text) {
  const el = makeElement(tag, id);
  if (className) { el.className = className; }
  if (text !== undefined) el._text = text;
  parent.appendChild(el);
  return el;
}
function buildPage() {
  const content = add(body, 'div', 'content-container', '');
  content.style.display = 'none';
  add(content, 'textarea', 'feedback-text', '');
  add(content, 'button', 'submit-btn', 'btn');
  add(content, 'button', 'insert-code-btn', 'btn');
  add(content, 'div', 'options-container', 'hidden');
  add(body, 'div', 'task-tabs-container', '');
  add(body, 'div', 'status-message', 'status-message').style.display = 'none';
  const badge = add(body, 'span', 'sse-status-indicator', 'sse-status-indicator');
  badge.setAttribute('data-sse-state', 'connected');
  const card = add(body, 'div', 'no-content-container', 'no-content-container');
  card.style.display = 'flex';
  add(card, 'div', 'hourglass-lottie', 'no-content-icon');
  const title = add(card, 'h2', '', 'no-content-title', 'Waiting for your AI');
  title.setAttribute('data-i18n', 'page.noContent.title');
  const description = add(card, 'p', '', 'no-content-description', 'A new question shows up here as soon as it arrives.');
  description.setAttribute('data-i18n', 'page.noContent.description');
  add(card, 'div', '', 'no-content-progress');
  const buttons = add(card, 'div', 'no-content-buttons', 'button-container no-content-buttons');
  buttons.style.display = 'block';
  add(buttons, 'button', 'close-btn', 'btn btn-secondary');
  add(card, 'div', 'no-content-status-message', 'status-message').style.display = 'none';
}

// ---- translations: two languages, and the same translateDOM() contract as i18n.js ----
const TEXT = {
  en: {
    'page.noContent.title': 'Waiting for your AI',
    'page.noContent.description': 'A new question shows up here as soon as it arrives.',
    'status.closedTitle': 'Service stopped',
    'status.closedHint': 'The service has stopped. You can close this tab.',
    'status.closingWebUI': 'Stopping service…',
  },
  zh: {
    'page.noContent.title': '等待 AI 提问',
    'page.noContent.description': 'AI 有新提问时，会马上显示在这里。',
    'status.closedTitle': '服务已关闭',
    'status.closedHint': '服务已停止，可以关闭这个标签页了。',
    'status.closingWebUI': '正在关闭服务…',
  },
};
let lang = 'en';
const windowListeners = {};
const documentListeners = {};
const I18N = {
  t(key) { return Object.prototype.hasOwnProperty.call(TEXT[lang], key) ? TEXT[lang][key] : key; },
  translateDOM(root) {
    const scope = root || body;
    allElements.forEach((el) => {
      if (!scope.contains(el)) return;
      const key = el.getAttribute('data-i18n');
      if (!key) return;
      const value = I18N.t(key);
      if (value !== key) el.textContent = value;
    });
  },
};
function setLanguage(next) {
  lang = next;
  I18N.translateDOM();
  (windowListeners['aiia:langchange'] || []).forEach((handler) => handler({}));
}

// ---- the service: what /api/tasks answers, and whether anything answers at all ----
const service = {
  up: true,
  tasks: [],
  requests: [],
  closeCalls: 0,
  submitCalls: [],
  failClose: false,
  refuseSecondStop: false,
};
function jsonResponse(payload, ok = true, status = 200) {
  return Promise.resolve({ ok, status, json: async () => payload, text: async () => JSON.stringify(payload) });
}
function fetchStub(url, options) {
  const path = String(url).split('?')[0];
  service.requests.push(path);
  if (path === '/static/lottie/sprout.json') {
    return Promise.resolve({ ok: true, status: 200, text: async () => JSON.stringify({ v: '5.12.1', layers: [] }) });
  }
  if (!service.up) return Promise.reject(new TypeError('Failed to fetch'));
  if (path === '/api/close') {
    service.closeCalls += 1;
    if (service.failClose) return jsonResponse({ status: 'error' }, false, 500);
    // A service that was told to stop does not answer a second stop request.
    if (service.closeCalls > 1 && service.refuseSecondStop) return Promise.reject(new TypeError('Failed to fetch'));
    return jsonResponse({ status: 'success' });
  }
  if (path === '/api/tasks') {
    return jsonResponse({ success: true, tasks: service.tasks.map((task) => Object.assign({}, task)), stats: {}, server_time: clock.now / 1000 });
  }
  const submit = /^\/api\/tasks\/([^/]+)\/submit$/.exec(path);
  if (submit) {
    service.submitCalls.push(submit[1]);
    service.tasks = service.tasks.map((task) => (task.task_id === submit[1] ? Object.assign({}, task, { status: 'completed' }) : task));
    return jsonResponse({ success: true, message: 'submitted' });
  }
  return jsonResponse({ success: true });
}

// ---- the stream: every EventSource the page opens; it opens when the service is up, errors when not ----
const streams = [];
function EventSourceStub(url) {
  this.url = url; this.closed = false; this.opened = false; this.listeners = {};
  this.addEventListener = (type, handler) => { (this.listeners[type] = this.listeners[type] || []).push(handler); };
  this.close = () => { this.closed = true; };
  streams.push(this);
  addTimer(() => {
    if (this.closed) return;
    if (service.up) { this.opened = true; if (this.onopen) this.onopen(); } else if (this.onerror) this.onerror();
  }, 0, false);
}
function startService() { service.up = true; }
function takeServiceDown() {
  service.up = false;
  streams.filter((stream) => stream.opened && !stream.closed).forEach((stream) => {
    stream.opened = false;
    if (stream.onerror) stream.onerror();
  });
}

const sandbox = {
  console: { debug() {}, error() {}, info() {}, log() {}, warn() {} },
  Array, Object, Promise, String, Number, Math, JSON, Set, Map, Error, TypeError, RegExp, Symbol, Date: FakeDate,
  URL, URLSearchParams, FormData: function FormData() { this.append = () => {}; },
  AbortController: function AbortController() { this.signal = { addEventListener() {} }; this.abort = () => {}; },
  AbortSignal: {},
  document: {
    body, head, documentElement, hidden: false, readyState: 'loading',
    addEventListener(type, handler) { (documentListeners[type] = documentListeners[type] || []).push(handler); },
    removeEventListener() {},
    createElement: (tag) => makeElement(tag),
    createDocumentFragment: () => makeElement('#fragment'),
    getElementById: (id) => find(id),
    querySelector: (selector) => queryAll(body, selector)[0] || null,
    querySelectorAll: (selector) => queryAll(body, selector),
  },
  fetch: fetchStub,
  EventSource: EventSourceStub,
  localStorage: { getItem: () => null, setItem() {}, removeItem() {} },
  sessionStorage: { getItem: () => null, setItem() {}, removeItem() {} },
  navigator: { onLine: true, userAgent: 'node' },
  location: { href: 'http://127.0.0.1:8080/', origin: 'http://127.0.0.1:8080', search: '', reloads: 0, replace() {}, reload() { this.reloads += 1; } },
  addEventListener(type, handler) { (windowListeners[type] = windowListeners[type] || []).push(handler); },
  removeEventListener() {},
  setTimeout: (fn, delay) => addTimer(fn, delay, false),
  clearTimeout: clearTimer,
  setInterval: (fn, delay) => addTimer(fn, delay, true),
  clearInterval: clearTimer,
  requestAnimationFrame: (fn) => addTimer(fn, 16, false),
  AIIA_I18N: I18N,
};
sandbox.window = sandbox;
sandbox.globalThis = sandbox;
vm.createContext(sandbox);
const run = (source) => vm.runInContext(source, sandbox);

// The sprout animation: every animation the page builds, and whether it was destroyed.
const lottieLog = { animations: [] };
sandbox.lottie = {
  loadAnimation(options) {
    const animation = {
      options, destroyed: false, isLoaded: true,
      addEventListener() {}, play() {}, pause() {}, resize() {},
      destroy() { this.destroyed = true; },
    };
    lottieLog.animations.push(animation);
    return animation;
  },
};
const liveAnimations = () => lottieLog.animations.filter((animation) => !animation.destroyed).length;

// What the other scripts of the page define and these two only call.
run('var selectedImages = []; var currentTasks = []; function clearAllImages() {}');
vm.runInContext(APP, sandbox, { filename: 'app.js' });
vm.runInContext(MULTI, sandbox, { filename: 'multi_task.js' });

// Stubbed where this test does not look: tab strip, task body, the new-task banner.
const spy = { notified: [], details: [] };
sandbox.renderTaskTabs = () => {};
sandbox.loadTaskDetails = (id) => { spy.details.push(id); sandbox.lastLoadedDetailsTaskId = id; };
sandbox.showNewTaskNotification = (count) => { spy.notified.push(count); };

// The page as the browser starts it: the waiting card, polling, the stream, the first list read.
async function boot() {
  buildPage();
  run('initHourglassAnimation()');
  await settle();
  sandbox.startTasksPolling();
  sandbox.startTasksHealthCheck();
  await advance(0);
  await sandbox.refreshTasksList();
  await advance(0);
}

function setHidden(hidden) {
  sandbox.document.hidden = hidden;
  (documentListeners.visibilitychange || []).forEach((handler) => handler({}));
}

const done = (value) => process.stdout.write(JSON.stringify(value));
const showing = () => {
  const card = find('no-content-container');
  const content = find('content-container');
  return card.style.display === 'flex' ? 'waiting-card' : content.style.display === 'block' ? 'question' : 'nothing';
};
const cardText = () => {
  const card = find('no-content-container');
  return {
    title: queryAll(card, '.no-content-title')[0].textContent,
    description: queryAll(card, '.no-content-description')[0].textContent,
    titleKey: queryAll(card, '.no-content-title')[0].getAttribute('data-i18n'),
    descriptionKey: queryAll(card, '.no-content-description')[0].getAttribute('data-i18n'),
    progress: queryAll(card, '.no-content-progress')[0].style.display || '',
    buttons: find('no-content-buttons').style.display,
    badge: find('sse-status-indicator').style.display || '',
    icon: find('hourglass-lottie').children.map((child) => child.getAttribute('data-test') || child.tagName),
  };
};
const WAITING = {
  title: 'Waiting for your AI',
  description: 'A new question shows up here as soon as it arrives.',
  titleKey: 'page.noContent.title',
  descriptionKey: 'page.noContent.description',
};
"""


def _harness(case_js: str) -> str:
    prelude = HARNESS.replace("__APP_JS__", json.dumps(str(APP_JS))).replace(
        "__MULTI_TASK_JS__", json.dumps(str(MULTI_TASK_JS))
    )
    body = "\n".join("  " + line for line in case_js.strip().splitlines())
    return (
        prelude
        + "\n(async () => {\n"
        + body
        + "\n})().catch((err) => { process.stderr.write(String(err && err.stack || err)); process.exit(1); });\n"
    )


def _run(case_js: str) -> dict:
    return json.loads(_run_node(_harness(case_js)))


def _function_body(source: str, name: str) -> str:
    match = re.search(rf"function\s+{name}\s*\([^)]*\)\s*\{{", source)
    assert match is not None, f"missing function {name}"
    depth = 0
    for idx in range(match.end() - 1, len(source)):
        char = source[idx]
        if char == "{":
            depth += 1
        elif char == "}":
            depth -= 1
            if depth == 0:
                return source[match.end() : idx]
    raise AssertionError(f"could not parse body for {name}")


# A case that starts on the waiting page and stops the service, the way the Stop button does.
STOP_SERVICE = """
    await boot();
    await sandbox.closeInterface();
    await advance(500);
    takeServiceDown();
"""

QUESTION = "{ task_id: 'q1', status: 'active', prompt: 'p', auto_resubmit_timeout: 0 }"


class TestTheReport(unittest.TestCase):
    def test_stop_then_ask_again_then_answer_leaves_the_normal_waiting_page(
        self,
    ) -> None:
        out = _run(
            STOP_SERVICE
            + f"""
            const closed = {{ showing: showing(), card: cardText(), live: liveAnimations() }};

            // The agent asks again: the service is started again and the open tab finds it.
            await advance(60000);
            startService();
            service.tasks = [{QUESTION}];
            await advance(40000);
            const asked = {{ showing: showing(), notified: spy.notified.slice(), details: spy.details.slice() }};

            // The answer goes in.
            find('feedback-text').value = 'ok';
            await sandbox.submitFeedback();
            await settle();
            done({{
              closed, asked,
              answered: {{ showing: showing(), card: cardText(), submitted: service.submitCalls, live: liveAnimations() }},
            }});
            """
        )
        assert out["closed"]["showing"] == "waiting-card"
        assert out["closed"]["card"]["title"] == "Service stopped"
        assert out["closed"]["card"]["buttons"] == "none"
        assert out["closed"]["live"] == 0, (
            "the sprout is put away behind the check mark"
        )
        assert out["asked"]["showing"] == "question"
        assert out["asked"]["notified"] == [1], (
            "the revived page tells about the question"
        )
        assert set(out["asked"]["details"]) == {"q1"}
        assert out["answered"]["submitted"] == ["q1"]
        assert out["answered"]["showing"] == "waiting-card"
        card = out["answered"]["card"]
        assert card["title"] == "Waiting for your AI", card
        assert card["description"].startswith("A new question")
        assert card["titleKey"] == "page.noContent.title"
        assert card["descriptionKey"] == "page.noContent.description"
        assert card["buttons"] == "block", "the Stop button is back"
        assert card["progress"] == "", "the progress dots are back"
        assert card["badge"] == "", "the connection badge is back"
        assert card["icon"] == [], "the check mark is gone"
        assert out["answered"]["live"] == 1, "the sprout is back"


class TestTheCardStaysWhileTheServiceIsGone(unittest.TestCase):
    def test_ten_minutes_of_failed_polls_and_reconnects_leave_the_card_alone(
        self,
    ) -> None:
        out = _run(
            STOP_SERVICE
            + """
            await advance(10 * 60 * 1000);
            setHidden(true);
            setHidden(false);
            await advance(60000);
            done({
              showing: showing(), card: cardText(), live: liveAnimations(),
              animations: lottieLog.animations.length, reloads: sandbox.location.reloads,
            });
            """
        )
        assert out["showing"] == "waiting-card"
        assert out["card"]["title"] == "Service stopped"
        assert out["card"]["icon"] == ["closed-check"]
        assert out["card"]["buttons"] == "none"
        assert out["live"] == 0
        assert out["animations"] == 1, "no sprout is built under the check mark"
        assert out["reloads"] == 0, (
            "a stopped service does not reload the page into an error"
        )

    def test_the_old_instance_that_answers_once_more_does_not_undo_the_card(
        self,
    ) -> None:
        out = _run(
            """
            await boot();
            await sandbox.closeInterface();
            await advance(1000);
            await sandbox.refreshTasksList();   // still the instance that was told to stop
            await settle();
            const insideGrace = { showing: showing(), title: cardText().title };
            await advance(5000);
            await sandbox.refreshTasksList();   // the same answer, after the grace: a service is there
            await settle();
            done({ insideGrace, afterGrace: { showing: showing(), card: cardText() } });
            """
        )
        assert out["insideGrace"] == {
            "showing": "waiting-card",
            "title": "Service stopped",
        }
        assert out["afterGrace"]["showing"] == "waiting-card"
        assert out["afterGrace"]["card"]["title"] == "Waiting for your AI"
        assert out["afterGrace"]["card"]["buttons"] == "block"


class TestTheCardIsLeftWhenTheServiceIsBack(unittest.TestCase):
    def test_a_question_inside_the_grace_shows_at_once(self) -> None:
        out = _run(
            f"""
            await boot();
            await sandbox.closeInterface();
            service.tasks = [{QUESTION}];
            await sandbox.refreshTasksList();
            await settle();
            done({{ showing: showing(), card: cardText(), notified: spy.notified.slice() }});
            """
        )
        assert out["showing"] == "question"
        assert out["notified"] == [1]
        assert out["card"]["title"] == "Waiting for your AI", (
            "the card behind the question is ready"
        )
        assert out["card"]["buttons"] == "block"

    def test_a_service_that_comes_back_without_a_question_gives_the_waiting_page(
        self,
    ) -> None:
        out = _run(
            STOP_SERVICE
            + """
            await advance(20000);
            startService();
            await advance(40000);
            done({ showing: showing(), card: cardText(), live: liveAnimations() });
            """
        )
        assert out["showing"] == "waiting-card"
        card = out["card"]
        assert card["title"] == "Waiting for your AI"
        assert card["buttons"] == "block"
        assert card["progress"] == ""
        assert card["icon"] == []
        assert out["live"] == 1

    def test_a_clock_set_back_does_not_hold_the_card_up(self) -> None:
        out = _run(
            """
            await boot();
            await sandbox.closeInterface();
            clock.now -= 3600 * 1000;
            await sandbox.refreshTasksList();
            await settle();
            done({ title: cardText().title });
            """
        )
        assert out["title"] == "Waiting for your AI"

    def test_a_tab_in_the_background_hears_the_service_come_back(self) -> None:
        out = _run(
            STOP_SERVICE
            + f"""
            setHidden(true);
            await advance(60000);
            startService();
            service.tasks = [{QUESTION}];
            await advance(60000);
            const hiddenNow = {{ showing: showing(), notified: spy.notified.slice(), card: cardText() }};
            setHidden(false);
            await advance(1000);
            done({{ hiddenNow, shown: {{ showing: showing(), live: liveAnimations() }} }});
            """
        )
        assert out["hiddenNow"]["showing"] == "question"
        assert out["hiddenNow"]["notified"] == [1], (
            "a page nobody is looking at still tells"
        )
        assert out["hiddenNow"]["card"]["title"] == "Waiting for your AI"
        assert out["shown"]["live"] == 1, "the sprout is built once the tab is shown"

    def test_every_stop_ask_answer_round_ends_on_the_waiting_page(self) -> None:
        out = _run(
            """
            await boot();
            const rounds = [];
            for (let round = 1; round <= 3; round += 1) {
              await sandbox.closeInterface();
              await advance(500);
              takeServiceDown();
              const closed = cardText().title;
              await advance(30000);
              startService();
              service.tasks = [{ task_id: 'q' + round, status: 'active', prompt: 'p', auto_resubmit_timeout: 0 }];
              await advance(40000);
              const asked = showing();
              find('feedback-text').value = 'ok';
              await sandbox.submitFeedback();
              await settle();
              rounds.push({ closed, asked, answered: showing(), title: cardText().title, key: cardText().titleKey, live: liveAnimations() });
            }
            done({ rounds, closeCalls: service.closeCalls });
            """
        )
        assert out["closeCalls"] == 3
        assert (
            out["rounds"]
            == [
                {
                    "closed": "Service stopped",
                    "asked": "question",
                    "answered": "waiting-card",
                    "title": "Waiting for your AI",
                    "key": "page.noContent.title",
                    "live": 1,
                }
            ]
            * 3
        )


class TestTheCopyOfTheCard(unittest.TestCase):
    def test_a_language_switch_translates_the_card_in_both_states(self) -> None:
        out = _run(
            """
            await boot();
            await sandbox.closeInterface();
            setLanguage('zh');
            const closedZh = cardText();
            clock.now += 10000;
            await sandbox.refreshTasksList();
            await settle();
            const waitingZh = cardText();
            setLanguage('en');
            done({ closedZh, waitingZh, waitingEn: cardText() });
            """
        )
        assert out["closedZh"]["title"] == "服务已关闭"
        assert out["closedZh"]["description"] == "服务已停止，可以关闭这个标签页了。"
        assert out["waitingZh"]["title"] == "等待 AI 提问"
        assert out["waitingZh"]["description"] == "AI 有新提问时，会马上显示在这里。"
        assert out["waitingEn"]["title"] == "Waiting for your AI"

    def test_a_second_render_does_not_take_the_card_for_the_waiting_page(self) -> None:
        out = _run(
            """
            await boot();
            sandbox.renderClosedTerminalState();
            sandbox.renderClosedTerminalState();
            clock.now += 10000;
            await sandbox.refreshTasksList();
            await settle();
            done({ card: cardText() });
            """
        )
        card = out["card"]
        assert card["title"] == "Waiting for your AI"
        assert card["titleKey"] == "page.noContent.title"
        assert card["buttons"] == "block"

    def test_showing_the_empty_page_again_keeps_the_buttons_off_the_card(self) -> None:
        # loadConfig() asks for the empty page when a service answers with no question. While the card
        # is up, that must not bring back the Stop button (it would do nothing: a press on the card
        # is ignored) before the card is left.
        out = _run(
            """
            await boot();
            run('config = { has_content: false }');   // a page that has loaded its config once
            await sandbox.closeInterface();
            run('showNoContentPage()');
            const whileUp = cardText();
            clock.now += 10000;
            await sandbox.refreshTasksList();
            await settle();
            run('showNoContentPage()');
            done({ whileUp, after: cardText() });
            """
        )
        assert out["whileUp"]["title"] == "Service stopped"
        assert out["whileUp"]["buttons"] == "none"
        assert out["after"]["title"] == "Waiting for your AI"
        assert out["after"]["buttons"] == "block"

    def test_leaving_when_the_card_is_not_up_changes_nothing(self) -> None:
        out = _run(
            """
            await boot();
            const before = cardText();
            const left = run('leaveClosedTerminalState()');
            const answered = run('noteServiceAnswered()');
            done({ before, after: cardText(), left, answered, animations: lottieLog.animations.length });
            """
        )
        assert out["left"] is False
        assert out["answered"] is False
        assert out["after"] == out["before"]
        assert out["animations"] == 1, "no second sprout"


class TestThePageKeepsItsStream(unittest.TestCase):
    def test_the_card_does_not_close_the_stream_and_the_page_keeps_retrying_it(
        self,
    ) -> None:
        out = _run(
            """
            await boot();
            const before = streams.filter((stream) => !stream.closed).length;
            await sandbox.closeInterface();
            const afterCard = streams.filter((stream) => !stream.closed).length;
            await advance(500);
            takeServiceDown();
            await advance(60000);
            done({ before, afterCard, total: streams.length, title: cardText().title });
            """
        )
        assert out["before"] == 1
        assert out["afterCard"] == 1, "the card leaves the stream open"
        assert out["total"] > 3, "and the stream is retried while the service is gone"
        assert out["title"] == "Service stopped"


class TestTheStopButtonIsPressedOnce(unittest.TestCase):
    def test_a_double_press_sends_one_request_and_never_reloads(self) -> None:
        out = _run(
            """
            await boot();
            service.refuseSecondStop = true;
            const first = sandbox.closeInterface();
            const second = sandbox.closeInterface();
            await Promise.all([first, second]);
            await advance(5000);
            done({ closeCalls: service.closeCalls, reloads: sandbox.location.reloads, title: cardText().title });
            """
        )
        assert out == {"closeCalls": 1, "reloads": 0, "title": "Service stopped"}

    def test_a_press_on_the_card_does_nothing(self) -> None:
        out = _run(
            """
            await boot();
            await sandbox.closeInterface();
            service.refuseSecondStop = true;
            await sandbox.closeInterface();
            await advance(5000);
            done({ closeCalls: service.closeCalls, reloads: sandbox.location.reloads });
            """
        )
        assert out == {"closeCalls": 1, "reloads": 0}

    def test_a_refused_stop_still_reloads_and_can_be_tried_again(self) -> None:
        out = _run(
            """
            await boot();
            service.failClose = true;
            await sandbox.closeInterface();
            await advance(2500);
            const reloadsAfterFailure = sandbox.location.reloads;
            const cardAfterFailure = cardText().title;
            service.failClose = false;
            await sandbox.closeInterface();
            done({ reloadsAfterFailure, cardAfterFailure, closeCalls: service.closeCalls, title: cardText().title });
            """
        )
        assert out == {
            "reloadsAfterFailure": 1,
            "cardAfterFailure": "Waiting for your AI",
            "closeCalls": 2,
            "title": "Service stopped",
        }


class TestTheWiring(unittest.TestCase):
    """The two calls the behaviour hangs on stay where they are."""

    def setUp(self) -> None:
        self.app = APP_JS.read_text(encoding="utf-8")
        self.multi = MULTI_TASK_JS.read_text(encoding="utf-8")

    def test_showing_a_question_leaves_the_card_first(self) -> None:
        body = _function_body(self.app, "showContentPage")
        self.assertIn("leaveClosedTerminalState()", body)
        self.assertLess(
            body.index("leaveClosedTerminalState()"),
            body.index('setElementDisplayById("content-container", "block")'),
        )

    def test_a_task_list_from_a_live_service_is_reported_before_it_is_applied(
        self,
    ) -> None:
        body = _function_body(self.multi, "fetchAndApplyTasks")
        report = body.index('typeof noteServiceAnswered === "function"')
        self.assertLess(report, body.index("updateTasksList(data.tasks)"))
        # Only an answer that says success is the service: an error page is not.
        self.assertLess(body.index("if (data.success)"), report)

    def test_the_card_leaves_the_stream_alone(self) -> None:
        self.assertNotIn(
            "_disconnectSSE", _function_body(self.app, "renderClosedTerminalState")
        )

    def test_the_grace_is_longer_than_the_stop_timer_of_the_service(self) -> None:
        # The service stops half a second after it answers /api/close (web_ui.py: Timer(0.5, ...)).
        match = re.search(r"const CLOSED_CARD_GRACE_MS = (\d+) \* 1000;", self.app)
        assert match is not None
        self.assertGreaterEqual(int(match.group(1)), 3)
        server = (REPO_ROOT / "src" / "ai_intervention_agent" / "web_ui.py").read_text(
            encoding="utf-8"
        )
        self.assertRegex(
            server, r"threading\.Timer\(\s*0\.5\s*,\s*self\.shutdown_server"
        )


if __name__ == "__main__":
    unittest.main()
