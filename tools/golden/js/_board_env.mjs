// A page for the board recorders: the countdowns, the task list and the notices of the old page.
//
// The real `multi_task.js` runs in one Node `vm` context with a fake clock, a fake `document`, a
// fake `fetch` and a fake session storage. The functions that only draw (tabs, rings colours,
// pages, notices) are replaced by spies that write one effect each, in the order in which the old
// page calls them. A small model of the server answers the requests of the page.
//
// A trace has the first state and a list of steps. A step is one call of the page that the Rust
// machine `Board` must answer: the time (`Date.now()`), the input in the shape of the Rust `Input`,
// the effects that came out in order, and the state keys that changed (`state`, flat with dotted
// keys) or went away (`gone`).
//
// Some things happen that are not an input of the board. A timer of a task switch fires, the server
// answers the activation of a task. They are the business of the page that wraps the board. The
// recorder runs them like any other event and records a step only when they end the lock of a
// switch (the input is `switch_settled`) or when they ask for a list (the input is `read_tasks`).
// Anything else that they change is an error: the board would miss it.

import vm from "node:vm";
import path from "node:path";
import { loadPageScripts, PAGE_JS } from "./_util.mjs";
import { Clock, makeFakeDate, flatten } from "./_live_env.mjs";

export const OFFLINE_KEY = "aiia:offline-recovered-at";
export const SEEN_KEY = "aiia:seen-task-ids";
export const SIGN_IN_KEY = "aiia.signInReloadAt";

const BOARD_TIMERS = {
  ensureSharedTaskCountdownTicker: "ticker",
  updateTasksList: "new_task_hint",
  tryApplyDeepLinkedTask: "deep_link",
};
// Timers that the page of a task switch owns. They run, and they are not effects of the board.
const FOREIGN_CREATORS = new Set(["switchTask", "_recoverFromFailedActivate"]);

function boardNamer(stack, wait) {
  for (const line of stack.split("\n")) {
    if (!line.includes("multi_task.js")) continue;
    const match = line.match(/^\s*at (?:async )?(?:new )?(.+?) \(/);
    const name = match ? match[1] : "";
    const base = name.split(".").pop();
    if (BOARD_TIMERS[base]) return { name: BOARD_TIMERS[base], record: true };
    if (base === "fetchAndApplyTasks") {
      // The 6 s limit of a read belongs to the page that sends the request. The other timer of
      // that function reads the list again at once.
      return wait === 6000 ? { name: "read_timeout", record: false } : { name: "read_again", record: true };
    }
    if (FOREIGN_CREATORS.has(base)) return { name: `page:${base}`, record: false };
    throw new Error(`a timer was created by an unknown function: ${line.trim()}`);
  }
  throw new Error(`a timer was created outside multi_task.js:\n${stack}`);
}

// ---- the server ----

// Enough of the task queue to give the page lists, details and extensions that look like the
// real ones: `remaining_time` is a whole number of seconds that counts down, `deadline` is the
// server's clock plus that number, and a finished task has zero.
export class Server {
  constructor(world, offsetS = 0) {
    this.world = world;
    this.offsetS = offsetS;
    this.tasks = [];
    this.typingLimit = 3;
    this.override = null;
  }

  now() {
    return this.world.clock.wall() / 1000 + this.offsetS;
  }

  add({ id, timeout = 60, status, prompt, label = null, iteration = null, options = null, defaults = null }) {
    const active = this.tasks.some((task) => task.status === "active");
    this.tasks.push({
      task_id: id,
      status: status ?? (active ? "pending" : "active"),
      prompt: prompt ?? `Question ${id}`,
      timeout,
      created: this.now(),
      extends_used: 0,
      typing_used: 0,
      label,
      iteration,
      options,
      defaults,
    });
  }

  find(id) {
    return this.tasks.find((task) => task.task_id === id);
  }

  remove(id) {
    this.tasks = this.tasks.filter((task) => task.task_id !== id);
  }

  complete(id) {
    const task = this.find(id);
    if (task) task.status = "completed";
  }

  activate(id) {
    const target = this.find(id);
    if (!target || target.status === "completed") return false;
    for (const task of this.tasks) if (task.status === "active") task.status = "pending";
    target.status = "active";
    return true;
  }

  setTimeout(id, timeout) {
    const task = this.find(id);
    if (task) task.timeout = timeout;
  }

  remaining(task, now) {
    if (task.status === "completed" || task.timeout <= 0) return 0;
    return Math.max(0, Math.trunc(task.timeout - (now - task.created)));
  }

  view(task, now) {
    const remaining = this.remaining(task, now);
    return {
      task_id: task.task_id,
      status: task.status,
      prompt: task.prompt.slice(0, 100),
      auto_resubmit_timeout: task.timeout,
      remaining_time: remaining,
      deadline: now + remaining,
      ...(task.label === null ? {} : { header_label: task.label }),
      ...(task.iteration === null ? {} : { iteration_label: task.iteration }),
    };
  }

  list() {
    const now = this.now();
    const open = this.tasks.filter((task) => task.status !== "completed").length;
    const list = {
      success: true,
      tasks: this.tasks.map((task) => this.view(task, now)),
      stats: {
        total: this.tasks.length,
        pending: this.tasks.filter((task) => task.status === "pending").length,
        active: this.tasks.filter((task) => task.status === "active").length,
        completed: this.tasks.length - open,
        max: 10,
      },
      server_time: now,
    };
    // A recorder script may change the list to something the server does not send in normal use.
    return this.override ? this.override(list) : list;
  }

  details(id) {
    const task = this.find(id);
    const now = this.now();
    if (!task) return { success: false, error: "Task not found" };
    return {
      success: true,
      server_time: now,
      task: {
        ...this.view(task, now),
        prompt: task.prompt,
        predefined_options: task.options,
        predefined_options_defaults: task.defaults,
        result: null,
      },
    };
  }

  extend(id, seconds) {
    const task = this.find(id);
    if (!task) return { ok: false, body: { success: false, error: "Task not found" } };
    if (task.typing_used >= this.typingLimit) {
      return { ok: false, body: { success: false, code: "extends_limit_reached", error: "extends_limit_reached" } };
    }
    task.typing_used += 1;
    task.timeout += seconds;
    const now = this.now();
    return {
      ok: true,
      body: {
        success: true,
        new_remaining_time: this.remaining(task, now),
        new_auto_resubmit_timeout: task.timeout,
        extends_used: task.extends_used,
        extends_max: 3,
      },
    };
  }
}

// ---- the page ----

const abortError = () => {
  const error = new Error("The operation was aborted.");
  error.name = "AbortError";
  error.code = 20;
  return error;
};

// What a recorder script may contain, in time order. Every step has `at` (monotonic ms).
//
//   { at, read: reason }             the page is asked to read the list (`fetchAndApplyTasks`)
//   { at, typed: true }              a key is pressed in the answer box
//   { at, hidden: true | false }     the page goes to the background, or comes back
//   { at, switch: id }               the reader switches to a task (the real `switchTask`)
//   { at, abort: true }              the poll stops and aborts the read in flight
//   { at, clear: id }                an answer was accepted: the countdown of the task ends
//   { at, server: (server) => ... }  change the model of the server
//   { at, page: { noContent, content } }       what the page shows
//   { at, storage: { key: value | null } }     the session storage
//   { at, composer: { text } }       what is in the answer box (`null`: no box)
//   { at, skew }                     the wall clock jumps by `skew` ms (timers are not moved)
//   { at, throttle: ms }             a repeating timer of the page runs at most this often
//   { at, until: true }              only run what is due
//
// Between scripted steps the world runs what is due, in time order: timers, then answers of the
// server. An answer takes `readMs`, `extendMs`, `detailsMs` or `activationMs` after the request. The
// outcome of the n-th request of each kind is the n-th entry of `reads`, `extends`, `details`,
// `activations` (the last one repeats; the default is `"ok"`).
export class BoardWorld {
  constructor(options = {}) {
    this.options = {
      readMs: 20,
      extendMs: 30,
      detailsMs: 30,
      activationMs: 40,
      reads: [],
      extends: [],
      details: [],
      activations: [],
      ...options,
    };
    this.clock = new Clock(boardNamer);
    this.server = new Server(this, options.serverOffsetS ?? 0);
    this.fx = [];
    this.steps = [];
    this.page = { noContent: false, content: false };
    this.composer = { text: null };
    this.storage = new Map(Object.entries(options.storage || {}));
    this.listeners = [];
    this.rings = new Map();
    this.pending = { reads: [], extends: [], details: [], activations: [] };
    this.counts = { reads: 0, extends: 0, details: 0, activations: 0 };
    this.tickets = 0;
    this.seq = 0;
    this.muted = 0;
    this.quiet = false;
    this.settled = 0;
    this.inStep = false;
    this.outside = [];
    this.currentTimer = null;
    this.ctx = this.load(options);
    this.initial = flatten(this.snapshot());
    this.previous = this.initial;
    this.config = { hidden: Boolean(options.hidden), deep_link: this.ctx.pendingDeepLinkedTaskId };
  }

  ringFor(taskId) {
    if (!this.rings.has(taskId)) {
      const world = this;
      const circle = {
        attrs: {},
        setAttribute(name, value) {
          this.attrs[name] = value;
        },
      };
      const number = {
        text: undefined,
        get textContent() {
          return this.text;
        },
        set textContent(value) {
          this.text = value;
          world.fx.push({ op: "draw", task_id: taskId, remaining: value, offset: circle.attrs["stroke-dashoffset"] });
        },
      };
      this.rings.set(taskId, {
        id: `countdown-${taskId}`,
        title: "",
        querySelector: (selector) => (selector === "circle" ? circle : selector === ".countdown-number" ? number : null),
      });
    }
    return this.rings.get(taskId);
  }

  element(id) {
    if (id.startsWith("countdown-")) return this.ringFor(id.slice("countdown-".length));
    if (id === "no-content-container") return { style: { display: this.page.noContent ? "flex" : "none" } };
    if (id === "content-container") return { style: { display: this.page.content ? "block" : "none" } };
    if (id === "feedback-text") return this.composer.text === null ? null : { value: this.composer.text };
    return null;
  }

  load(options) {
    const world = this;
    const clock = this.clock;
    const document = {
      hidden: Boolean(options.hidden),
      addEventListener: (type, fn) => world.listeners.push({ target: "document", type, fn }),
      getElementById: (id) => world.element(id),
      querySelector: () => null,
      querySelectorAll: () => [],
      contains: () => true,
      body: { contains: () => true },
      documentElement: { setAttribute() {}, getAttribute: () => null },
    };
    const sessionStorage = {
      getItem: (key) => (world.storage.has(key) ? world.storage.get(key) : null),
      setItem(key, value) {
        world.storage.set(key, String(value));
        world.fx.push({ op: "store", key, value: String(value) });
      },
      removeItem(key) {
        world.storage.delete(key);
        world.fx.push({ op: "unstore", key });
      },
    };
    class FakeSignal {
      constructor() {
        this.aborted = false;
        this.listeners = [];
        this.ticket = undefined;
      }
    }
    class FakeAbortController {
      constructor() {
        this.signal = new FakeSignal();
      }

      abort() {
        const signal = this.signal;
        if (signal.aborted) return;
        signal.aborted = true;
        if (!world.quiet && signal.ticket !== undefined) world.fx.push({ op: "abort_read", ticket: signal.ticket });
        for (const fn of signal.listeners) fn();
      }
    }
    const globals = {
      Date: makeFakeDate(clock),
      document,
      navigator: {},
      location: { search: options.search ?? "", reload: () => world.fx.push({ op: "reload" }) },
      URLSearchParams,
      CustomEvent: class {
        constructor(type, init = {}) {
          this.type = type;
          this.detail = init.detail;
        }
      },
      dispatchEvent: (event) => {
        if (event.type === "taskSwitchComplete") world.settled += 1;
        return true;
      },
      addEventListener: (type, fn) => world.listeners.push({ target: "window", type, fn }),
      setTimeout: (fn, delay) => clock.schedule(world, fn, delay, false),
      clearTimeout: (id) => clock.clear(world, id),
      setInterval: (fn, delay) => clock.schedule(world, fn, delay, true),
      clearInterval: (id) => clock.clear(world, id),
      console: { log() {}, info() {}, warn() {}, error() {}, debug() {} },
      sessionStorage,
      AbortController: FakeAbortController,
      selectedImages: [],
      fetch: (url, init = {}) => world.fetch(url, init),
      fetchWithTimeout: (url, init) => world.fetchWithTimeout(url, init),
    };
    // `hasLoadedTaskSnapshot` is an effect (`snapshot_loaded`) the first time it turns true.
    let loaded = false;
    const accessors = {
      hasLoadedTaskSnapshot: {
        configurable: true,
        enumerable: true,
        get: () => loaded,
        set: (value) => {
          if (value && !loaded) world.fx.push({ op: "snapshot_loaded" });
          loaded = Boolean(value);
        },
      },
    };
    const ctx = loadPageScripts([path.join(PAGE_JS, "multi_task.js")], globals, accessors);
    ctx.window.AIIA_I18N = { t: (key) => key };
    this.spy(ctx);
    this.fx.length = 0;
    return ctx;
  }

  // Replace what only draws, or asks the page for something, with a spy that writes an effect.
  spy(ctx) {
    const world = this;
    const push = (effect) => world.fx.push(effect);
    const loud = (name, make) => {
      ctx[name] = (...args) => {
        if (world.muted === 0) push(make(...args));
      };
    };
    loud("renderTaskTabs", () => ({ op: "render_tabs" }));
    loud("updateCountdownRingColors", (from, to) => ({ op: "recolor_rings", from: from ?? null, to: to ?? null }));
    loud("showRememberedOptionsOfActiveTask", () => ({ op: "show_remembered_options" }));
    loud("updateDescriptionDisplay", () => ({ op: "show_details", task_id: ctx.activeTaskId }));
    loud("maybeApplyPendingInputFocus", () => ({ op: "apply_pending_focus" }));
    ctx.updateOptionsDisplay = () => {};
    ctx.updateFeedbackPlaceholder = () => {};
    ctx.showContentPage = () => {
      world.page = { noContent: false, content: true };
      push({ op: "show_content_page" });
    };
    ctx.showNoContentPage = () => {
      world.page = { noContent: true, content: false };
      push({ op: "show_no_content_page" });
    };
    ctx.noteServiceAnswered = () => push({ op: "service_answered" });
    ctx.rememberUnsentText = (removed, completed) => {
      if (removed.length || completed.length) push({ op: "remember_unsent", removed: [...removed], completed: [...completed] });
    };
    ctx.parkComposerOf = () => {};
    ctx.loadComposerOf = (taskId, previousTaskId) => push({ op: "active_changed", from: previousTaskId ?? null, to: taskId ?? null });
    ctx.showNewTaskNotification = (count, _taskIds, summary) => push({ op: "notify", count, summary });
    ctx._afterNotificationSettings = (callback) => {
      const before = world.fx.length;
      callback();
      const [notify] = world.fx.splice(before);
      push({ op: "notify_after_settings", count: notify.count, summary: notify.summary });
    };
    // The first call that `autoSubmitTask` makes after its gate. What it sends is another recorder's job.
    ctx.collectTypedFeedbackForTask = (taskId) => {
      push({ op: "auto_submit", task_id: taskId });
      return "";
    };
    ctx.showStatus = (text, kind) => {
      if (text === "status.signInEnded" && kind === "error") push({ op: "show_sign_in_ended" });
    };

    const clearLocal = ctx.clearTaskLocalState;
    ctx.clearTaskLocalState = (taskId) => {
      clearLocal(taskId);
      if (taskId !== null && taskId !== undefined && String(taskId)) push({ op: "forget_task", task_id: String(taskId) });
    };
    const rememberOptions = ctx.rememberTaskOptionSet;
    ctx.rememberTaskOptionSet = (taskId, options, defaults) => {
      const before = ctx.taskOptionSets[String(taskId)];
      rememberOptions(taskId, options, defaults);
      const after = ctx.taskOptionSets[String(taskId)];
      if (after !== before) push({ op: "remember_options", task_id: String(taskId), options: after.options, defaults: after.defaults });
    };
    const realDetails = ctx.loadTaskDetails;
    ctx.loadTaskDetails = (taskId) => (world.muted > 0 ? Promise.resolve() : realDetails(taskId));
    const realSwitch = ctx.switchTask;
    ctx.switchTask = (taskId) => {
      if (world.currentTimer === "deep_link") {
        push({ op: "switch_task", task_id: taskId });
        return Promise.resolve();
      }
      return realSwitch(taskId);
    };
    const realRead = ctx.fetchAndApplyTasks;
    ctx.fetchAndApplyTasks = (reason) => {
      if (!world.inStep) world.outside.push(reason);
      const promise = realRead(reason);
      promise.then((ok) => push({ op: "read_finished", reason, ok }));
      return promise;
    };
  }

  fetch(url, init) {
    const world = this;
    if (url === "/api/tasks") {
      if (init.cache !== "no-store") throw new Error("the list is read with cache: no-store");
      this.tickets += 1;
      const ticket = this.tickets;
      const signal = init.signal;
      signal.ticket = ticket;
      // The limit timer was set a moment ago by the same call. It stops this ticket.
      const limit = [...this.clock.timers].reverse().find((timer) => timer.name === "read_timeout" && timer.ticket === undefined);
      if (limit) limit.ticket = ticket;
      this.fx.push({ op: "fetch_tasks", ticket });
      return new Promise((resolve, reject) => {
        const read = {
          ticket,
          resolve,
          reject,
          snapshot: this.server.list(),
          outcome: this.outcome("reads"),
          due: this.clock.mono + this.options.readMs,
          seq: ++this.seq,
        };
        this.pending.reads.push(read);
        signal.listeners.push(() => {
          world.pending.reads = world.pending.reads.filter((other) => other !== read);
          reject(abortError());
        });
      });
    }
    const extend = /^\/api\/tasks\/([^/]+)\/extend$/.exec(url);
    if (extend) {
      const taskId = decodeURIComponent(extend[1]);
      const body = JSON.parse(init.body);
      if (body.seconds !== 60 || body.reason !== "typing") throw new Error(`unexpected extension ${init.body}`);
      this.fx.push({ op: "extend", task_id: taskId });
      return new Promise((resolve, reject) => {
        this.pending.extends.push({
          task_id: taskId,
          resolve,
          reject,
          outcome: this.outcome("extends"),
          due: this.clock.mono + this.options.extendMs,
          seq: ++this.seq,
        });
      });
    }
    throw new Error(`unexpected fetch ${url}`);
  }

  fetchWithTimeout(url) {
    const match = /^\/api\/tasks\/([^/]+)(\/activate)?$/.exec(url);
    if (match && !match[2]) {
      const taskId = decodeURIComponent(match[1]);
      this.fx.push({ op: "load_details", task_id: taskId });
      return new Promise((resolve, reject) => {
        this.pending.details.push({
          task_id: taskId,
          resolve,
          reject,
          outcome: this.outcome("details"),
          due: this.clock.mono + this.options.detailsMs,
          seq: ++this.seq,
        });
      });
    }
    if (match) {
      return new Promise((resolve, reject) => {
        this.pending.activations.push({
          task_id: decodeURIComponent(match[1]),
          resolve,
          reject,
          outcome: this.outcome("activations"),
          due: this.clock.mono + this.options.activationMs,
          seq: ++this.seq,
        });
      });
    }
    // The feedback prompts: nobody answers.
    return new Promise(() => {});
  }

  snapshot() {
    return JSON.parse(
      JSON.stringify(
        vm.runInContext(
          `({
            hidden: !!document.hidden,
            active: activeTaskId,
            snapshot_loaded: !!hasLoadedTaskSnapshot,
            tasks: JSON.stringify((currentTasks || []).map((task) => task.task_id)),
            countdowns: Object.fromEntries(Object.keys(taskCountdowns).map((id) => [id, {
              remaining: taskCountdowns[id].remaining,
              timeout: taskCountdowns[id].timeout,
              running: taskCountdowns[id].timer === TASK_COUNTDOWN_SHARED_TIMER_SENTINEL,
            }])),
            ticker: !!tasksCountdownTickerTimer,
            deadlines: { ...window.taskDeadlines },
            offset_s: window.serverTimeOffset,
            attempts: { ...autoSubmitAttempted },
            typing_at_ms: window.lastFeedbackTypingAtMs,
            typing_task: window.lastFeedbackTypingTaskId,
            extend_in_flight: !!window.__aiiaTypingAutoExtendInFlight,
            extend_next_at_ms: window.__aiiaTypingAutoExtendNextAtMs,
            extend_blocked: Object.fromEntries(
              Object.keys(window.__aiiaTypingAutoExtendBlocked)
                .filter((id) => window.__aiiaTypingAutoExtendBlocked[id])
                .map((id) => [id, true]),
            ),
            pending_new_tasks: pendingNewTaskCount,
            pending_summary: pendingNewTaskSummary,
            hint_timer: !!newTaskHintTimer,
            deep_link: pendingDeepLinkedTaskId,
            last_details: window.lastLoadedDetailsTaskId,
            switching: isManualSwitching,
            switch_seq: manualSwitchSeq,
            held_read: taskListReadAfterSwitch,
            read_in_flight: !!tasksPollAbortController,
            sign_in_reload_at_ms: _signInReloadAtMs,
            sign_in_notice_at_ms: _signInNoticeAtMs,
          })`,
          this.ctx,
        ),
        (_key, value) => (value === undefined ? null : value),
      ),
    );
  }

  // The state keys that changed and the ones that went away since the last step.
  stateChanges() {
    const now = flatten(this.snapshot());
    const state = {};
    for (const key of Object.keys(now)) if (!Object.is(this.previous[key], now[key]) && this.previous[key] !== now[key]) state[key] = now[key];
    const gone = Object.keys(this.previous).filter((key) => !(key in now));
    this.previous = now;
    return { state, gone };
  }

  async flush() {
    for (let i = 0; i < 60; i += 1) await Promise.resolve();
  }

  // Run one call of the page that the board must answer, and write the step.
  async step(input, action) {
    this.fx.length = 0;
    this.outside = [];
    const at = this.clock.wall();
    this.inStep = true;
    action();
    await this.flush();
    this.inStep = false;
    this.steps.push({ at, input, effects: this.fx.map((effect) => ({ ...effect })), ...this.stateChanges() });
  }

  // Run something that the page of a task switch owns. It is a step only when it ends the lock or
  // asks for a list.
  async foreign(action) {
    this.fx.length = 0;
    this.outside = [];
    this.settled = 0;
    const at = this.clock.wall();
    this.inStep = false;
    action();
    await this.flush();
    let input = null;
    if (this.settled > 0) {
      input = { kind: "switch_settled" };
      if (this.outside.length > 1) throw new Error("a lock opened and asked for more than one list");
    } else if (this.outside.length === 1) {
      input = { kind: "read_tasks", reason: this.outside[0] };
    } else if (this.outside.length > 1) {
      throw new Error("a page event asked for more than one list");
    }
    if (input === null) {
      const { state, gone } = (() => {
        const now = flatten(this.snapshot());
        const changed = Object.keys(now).filter((key) => this.previous[key] !== now[key]);
        return { state: changed, gone: Object.keys(this.previous).filter((key) => !(key in now)) };
      })();
      if (this.fx.length || state.length || gone.length) {
        throw new Error(`a page event changed what the board holds: ${JSON.stringify({ fx: this.fx, state, gone })}`);
      }
      return;
    }
    this.steps.push({ at, input, effects: this.fx.map((effect) => ({ ...effect })), ...this.stateChanges() });
  }

  outcome(kind) {
    const list = this.options[kind];
    const index = this.counts[kind];
    this.counts[kind] += 1;
    if (list.length === 0) return "ok";
    return list[Math.min(index, list.length - 1)];
  }

  // The facts that the Rust input carries beside the answer.
  facts() {
    return {
      page: { showing_no_content: this.page.noContent, showing_content: this.page.content },
      storage: {
        offline_mark: this.storage.has(OFFLINE_KEY) ? this.storage.get(OFFLINE_KEY) : null,
        seen_ids: this.storage.has(SEEN_KEY) ? this.storage.get(SEEN_KEY) : null,
      },
    };
  }

  async answerRead(read) {
    this.pending.reads = this.pending.reads.filter((other) => other !== read);
    const outcome = read.outcome;
    let response;
    let result;
    if (outcome === "ok" || outcome === "unsuccessful") {
      const body = outcome === "ok" ? read.snapshot : { success: false, error: "no" };
      response = { status: 200, ok: true, json: async () => JSON.parse(JSON.stringify(body)) };
      result = { kind: "body", body: JSON.parse(JSON.stringify(body)), ...this.facts() };
    } else if (outcome === "signed_out") {
      const typed = this.ctx._hasTypedInput();
      response = { status: 401, ok: false, json: async () => ({}) };
      const mark = this.storage.has(SIGN_IN_KEY) ? this.storage.get(SIGN_IN_KEY) : null;
      result = { kind: "signed_out", typed_input: typed, reload_mark: mark };
    } else if (outcome === "fail") {
      response = null;
      result = { kind: "failed" };
    } else if (outcome === "http500") {
      response = { status: 500, ok: false, json: async () => ({}) };
      result = { kind: "failed" };
    } else if (outcome === "badjson") {
      response = {
        status: 200,
        ok: true,
        json: async () => {
          throw new SyntaxError("Unexpected token");
        },
      };
      result = { kind: "failed" };
    } else {
      throw new Error(`unknown read outcome ${outcome}`);
    }
    await this.step({ kind: "read_answered", ticket: read.ticket, result }, () => {
      if (response === null) read.reject(new TypeError("Failed to fetch"));
      else read.resolve(response);
    });
  }

  async answerExtend(request) {
    this.pending.extends = this.pending.extends.filter((other) => other !== request);
    const outcome = request.outcome;
    let input;
    let action;
    if (outcome === "ok" || outcome === "limit" || outcome === "invalid") {
      let answer;
      if (outcome === "ok") answer = this.server.extend(request.task_id, 60);
      else if (outcome === "limit") answer = { ok: false, body: { success: false, code: "extends_limit_reached", error: "extends_limit_reached" } };
      else answer = { ok: false, body: { success: false, code: "invalid_seconds", error: "invalid_seconds" } };
      input = { kind: "extend_answered", task_id: request.task_id, ok: answer.ok, body: answer.body };
      action = () => request.resolve({ ok: answer.ok, json: async () => JSON.parse(JSON.stringify(answer.body)) });
    } else if (outcome === "fail") {
      input = { kind: "extend_answered", task_id: request.task_id, ok: false, body: null };
      action = () => request.reject(new TypeError("Failed to fetch"));
    } else if (outcome === "null_body") {
      input = { kind: "extend_answered", task_id: request.task_id, ok: true, body: null };
      action = () => request.resolve({ ok: true, json: async () => null });
    } else if (outcome === "unsuccessful") {
      const body = { success: false, error: "no" };
      input = { kind: "extend_answered", task_id: request.task_id, ok: true, body };
      action = () => request.resolve({ ok: true, json: async () => ({ ...body }) });
    } else {
      throw new Error(`unknown extend outcome ${outcome}`);
    }
    await this.step(input, action);
  }

  async answerDetails(request) {
    this.pending.details = this.pending.details.filter((other) => other !== request);
    const outcome = request.outcome;
    if (outcome === "fail") {
      await this.step({ kind: "details_loaded", task_id: request.task_id, response: null }, () => request.reject(new TypeError("Failed to fetch")));
      return;
    }
    const body = outcome === "missing" ? { success: false, error: "Task not found" } : this.server.details(request.task_id);
    await this.step({ kind: "details_loaded", task_id: request.task_id, response: JSON.parse(JSON.stringify(body)) }, () =>
      request.resolve({ ok: true, json: async () => JSON.parse(JSON.stringify(body)) }),
    );
  }

  async answerActivation(request) {
    this.pending.activations = this.pending.activations.filter((other) => other !== request);
    const outcome = request.outcome;
    await this.foreign(() => {
      if (outcome === "fail") request.reject(new TypeError("Failed to fetch"));
      else if (outcome === "refused") request.resolve({ json: async () => ({ success: false, error: "no" }) });
      else {
        this.server.activate(request.task_id);
        request.resolve({ json: async () => ({ success: true }) });
      }
    });
  }

  async fireTimer(timer) {
    if (timer.name === "ticker" || timer.name === "new_task_hint" || timer.name === "deep_link" || timer.name === "read_again") {
      await this.step({ kind: "timer", timer: timer.name }, () => {
        this.currentTimer = timer.name;
        try {
          timer.fn();
        } finally {
          this.currentTimer = null;
        }
      });
    } else if (timer.name === "read_timeout") {
      if (timer.ticket === undefined) throw new Error("a read limit fired for no request");
      await this.step({ kind: "read_answered", ticket: timer.ticket, result: { kind: "failed" } }, () => {
        this.quiet = true;
        try {
          timer.fn();
        } finally {
          this.quiet = false;
        }
      });
    } else if (timer.name.startsWith("page:")) {
      await this.foreign(() => timer.fn());
    } else {
      throw new Error(`unknown timer ${timer.name}`);
    }
  }

  nextAnswer() {
    let best = null;
    for (const [kind, list] of Object.entries(this.pending)) {
      for (const item of list) {
        if (item.outcome === "hang") continue;
        if (!best || item.due < best.item.due || (item.due === best.item.due && item.seq < best.item.seq)) best = { kind, item };
      }
    }
    return best;
  }

  // Run everything that is due up to and including `time` (monotonic ms).
  async runUntil(time) {
    for (;;) {
      const timer = this.clock.next();
      const answer = this.nextAnswer();
      const candidates = [];
      if (timer) candidates.push({ due: timer.due, rank: 0, kind: "timer", item: timer });
      if (answer) candidates.push({ due: answer.item.due, rank: 1, kind: "answer", item: answer });
      candidates.sort((a, b) => a.due - b.due || a.rank - b.rank);
      const first = candidates[0];
      if (!first || first.due > time) break;
      this.clock.mono = Math.max(this.clock.mono, first.due);
      if (first.kind === "timer") {
        this.clock.take(first.item);
        await this.fireTimer(first.item);
      } else {
        const { kind, item } = first.item;
        if (kind === "reads") await this.answerRead(item);
        else if (kind === "extends") await this.answerExtend(item);
        else if (kind === "details") await this.answerDetails(item);
        else await this.answerActivation(item);
      }
    }
    this.clock.mono = Math.max(this.clock.mono, time);
  }

  async run(steps) {
    for (const step of steps) {
      await this.runUntil(step.at);
      this.clock.mono = Math.max(this.clock.mono, step.at);
      if (step.skew !== undefined) this.clock.skew += step.skew;
      if (step.throttle !== undefined) this.clock.throttle.ticker = step.throttle;
      if (step.server) step.server(this.server);
      if (step.page) this.page = { ...this.page, ...step.page };
      if (step.composer) this.composer = { ...this.composer, ...step.composer };
      if (step.storage) {
        for (const [key, value] of Object.entries(step.storage)) {
          if (value === null) this.storage.delete(key);
          else this.storage.set(key, value);
        }
      }
      if (step.read !== undefined) {
        await this.step({ kind: "read_tasks", reason: step.read }, () => this.ctx.fetchAndApplyTasks(step.read));
      } else if (step.typed) {
        await this.step({ kind: "typed" }, () => this.ctx.handleRealtimeTextareaAutosave({}));
      } else if (step.hidden !== undefined) {
        await this.step({ kind: "visibility", hidden: step.hidden }, () => {
          this.ctx.document.hidden = step.hidden;
          for (const l of this.listeners) if (l.target === "document" && l.type === "visibilitychange") l.fn({});
        });
      } else if (step.switch !== undefined) {
        const target = typeof step.switch === "function" ? step.switch(this) : step.switch;
        await this.step({ kind: "switch_began", task_id: target }, () => {
          this.muted += 1;
          try {
            this.ctx.switchTask(target);
          } finally {
            this.muted -= 1;
          }
        });
      } else if (step.abort) {
        await this.step({ kind: "abort_read" }, () => this.ctx.stopTasksPolling({ keepSse: true }));
      } else if (step.clear !== undefined) {
        const target = typeof step.clear === "function" ? step.clear(this) : step.clear;
        await this.step({ kind: "clear_countdown", task_id: target }, () => this.ctx._clearTaskCountdown(target));
      }
    }
  }

  trace() {
    return { config: this.config, initial: this.initial, steps: this.steps };
  }
}
