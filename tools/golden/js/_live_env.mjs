// A world of page tabs for the live-update recorders.
//
// Each tab runs the real `multi_task.js` in its own Node `vm` context. A tab sees a fake clock, a
// fake `document`, a fake `EventSource` and a fake `BroadcastChannel` that connects it to the other
// tabs of the world. The recorders replace `fetchAndApplyTasks` (the list read belongs to another
// module) and `_setSseStatus` (it only writes the DOM) with spies, so that every call that the page
// makes to the outside shows up as one effect of the step that caused it.
//
// A trace has the first state of the page and a list of steps. A step has the time (`Date.now()`)
// at which the page was called, the input that called it, the effects that came out and the keys of
// the page state that changed (flat, with dotted keys). The Rust replay feeds the inputs of one tab
// into `LiveSync` and compares effects and state.
//
// Time has two parts. The monotonic part drives the timers. The wall part is what `Date.now()`
// returns, and a recorder can make it jump (`skew`) without moving the timers, as a changed system
// clock does.

import vm from "node:vm";
import { loadPageScripts, PAGE_JS } from "./_util.mjs";
import path from "node:path";

export const START_WALL_MS = 1_700_000_000_000;

// The function that calls `setTimeout` names the timer. A timer that no listed function creates is
// a surprise, and the world stops with an error.
const TIMER_CREATORS = [
  ["scheduleNextTasksPoll", "poll"],
  ["startTasksHealthCheck", "health_check"],
  ["_scheduleSharedSseFetch", "debounce"],
  ["_scheduleSseLeaderElection", "election"],
  ["_startSseSharedWatchdog", "watchdog"],
  ["_becomeSseLeader", "heartbeat"],
];

function timerNameFromStack(stack) {
  for (const line of stack.split("\n")) {
    if (!line.includes("multi_task.js")) continue;
    const match = line.match(/^\s*at (?:async )?(?:new )?(.+?) \(/);
    const name = match ? match[1] : "";
    for (const [creator, timer] of TIMER_CREATORS) {
      if (name === creator || name.endsWith(`.${creator}`)) return timer;
    }
    if (/(^|\.)onerror$/.test(name)) return "reconnect";
    throw new Error(`a timer was created by an unknown function: ${line.trim()}`);
  }
  throw new Error(`a timer was created outside multi_task.js:\n${stack}`);
}

// How a clock names a timer: from the stack of the call that created it. A namer returns the
// name and whether the timer is an effect of the machine (`record`). The live recorders name every
// timer by the function that created it and record all of them. The board recorder has timers that
// belong to the page and not to the machine, and says so with `record: false`.
const liveNamer = (stack) => ({ name: timerNameFromStack(stack), record: true });

export class Clock {
  constructor(namer = liveNamer) {
    this.mono = 0;
    this.skew = 0;
    this.seq = 0;
    this.timers = [];
    this.names = new Map();
    this.namer = namer;
    // Longest wait that a repeating timer of this name may have, for a page in the background.
    this.throttle = {};
  }

  wall() {
    return START_WALL_MS + this.mono + this.skew;
  }

  schedule(tab, fn, delay, repeat) {
    const wait = Math.max(0, Number(delay) || 0);
    const { name, record } = this.namer(new Error().stack, wait);
    this.seq += 1;
    const timer = { id: this.seq, tab, fn, due: this.mono + wait, wait, repeat, name, record, live: true };
    this.timers.push(timer);
    this.names.set(timer.id, { name, record });
    if (record) tab.fx.push({ op: "set_timer", timer: name, delay_ms: delay, repeat });
    return timer.id;
  }

  clear(tab, id) {
    const known = this.names.get(id);
    if (known === undefined) return;
    if (known.record) tab.fx.push({ op: "clear_timer", timer: known.name });
    const found = this.timers.find((timer) => timer.id === id);
    if (found) found.live = false;
    this.timers = this.timers.filter((timer) => timer.live);
  }

  next() {
    let best = null;
    for (const timer of this.timers) {
      if (!best || timer.due < best.due || (timer.due === best.due && timer.id < best.id)) best = timer;
    }
    return best;
  }

  // Take the timer out of the queue (or set its next due time, for an interval) and return it.
  take(timer) {
    if (timer.repeat) {
      timer.due += Math.max(1, timer.wait, this.throttle[timer.name] ?? 0);
    } else {
      timer.live = false;
      this.timers = this.timers.filter((other) => other.live);
    }
  }
}

export function makeFakeDate(clock) {
  const RealDate = Date;
  function FakeDate(...args) {
    return args.length ? new RealDate(...args) : new RealDate(clock.wall());
  }
  FakeDate.now = () => clock.wall();
  FakeDate.parse = RealDate.parse;
  FakeDate.UTC = RealDate.UTC;
  FakeDate.prototype = RealDate.prototype;
  return FakeDate;
}

// The page state as a flat object with dotted keys, and the keys that changed between two of them.
// A trace holds the first state and then only the changes, which keeps the vector files small.
export function flatten(value, prefix = "", out = {}) {
  for (const [key, inner] of Object.entries(value)) {
    if (inner !== null && typeof inner === "object") flatten(inner, `${prefix}${key}.`, out);
    else out[`${prefix}${key}`] = inner;
  }
  return out;
}

export function changes(before, after) {
  const delta = {};
  for (const key of Object.keys(after)) if (before[key] !== after[key]) delta[key] = after[key];
  return delta;
}

// Everything a trace needs to know about one tab.
class Tab {
  constructor(world, name, config) {
    this.world = world;
    this.name = name;
    this.config = {
      client_id: config.clientId,
      hidden: Boolean(config.hidden),
      event_source: config.eventSource !== false,
      channel: config.channel || "works",
      translation: config.translation ?? null,
    };
    this.fx = [];
    this.sources = [];
    this.sourceSeq = 0;
    this.reads = [];
    this.channel = null;
    this.randomNext = null;
    this.randomUsed = 0;
    this.listeners = [];
    this.debug = [];
    this.steps = [];
    this.readOutcomes = config.reads || [];
    this.autoReads = config.autoReads !== false;
    this.readCount = 0;
    this.ctx = this.load(config);
    this.initial = flatten(this.snapshot());
    this.previous = this.initial;
  }

  load(config) {
    const tab = this;
    const clock = this.world.clock;
    const FakeMath = Object.create(Math);
    FakeMath.random = () => {
      if (tab.randomNext === null) throw new Error("Math.random was called without a planned value");
      tab.randomUsed += 1;
      return tab.randomNext;
    };
    const document = {
      hidden: this.config.hidden,
      addEventListener(type, fn) {
        tab.listeners.push({ target: "document", type, fn });
        tab.fx.push({ op: "listen", event: type });
      },
      getElementById: () => null,
      querySelector: () => null,
      querySelectorAll: () => [],
      body: { contains: () => true },
      documentElement: { setAttribute() {} },
    };
    const globals = {
      Date: makeFakeDate(clock),
      Math: FakeMath,
      document,
      navigator: {},
      setTimeout: (fn, delay) => clock.schedule(tab, fn, delay, false),
      clearTimeout: (id) => clock.clear(tab, id),
      setInterval: (fn, delay) => clock.schedule(tab, fn, delay, true),
      clearInterval: (id) => clock.clear(tab, id),
      addEventListener(type, fn) {
        tab.listeners.push({ target: "window", type, fn });
        tab.fx.push({ op: "listen", event: type });
      },
      console: {
        log() {},
        info() {},
        warn() {},
        error() {},
        debug: (...args) => tab.debug.push(JSON.parse(JSON.stringify(args, (_k, v) => (v === undefined ? null : v)))),
      },
      AbortController: class {
        abort() {
          tab.fx.push({ op: "abort_read" });
        }
      },
      fetch: async () => {
        throw new Error("the live recorders do not read the network");
      },
    };
    if (config.eventSource !== false) {
      globals.EventSource = function EventSource(url) {
        tab.sourceSeq += 1;
        this.__id = tab.sourceSeq;
        this.url = url;
        this.listeners = {};
        this.closed = false;
        this.addEventListener = (type, fn) => {
          (this.listeners[type] ||= []).push(fn);
        };
        this.close = () => {
          this.closed = true;
          tab.fx.push({ op: "close_source", source: this.__id });
        };
        tab.sources.push(this);
        tab.fx.push({ op: "open_source", source: this.__id, url });
      };
    }
    if (this.config.channel !== "none") {
      globals.BroadcastChannel = function BroadcastChannel(channelName) {
        if (tab.config.channel === "broken") throw new Error("BroadcastChannel is not allowed here");
        this.name = channelName;
        this.onmessage = null;
        this.closed = false;
        this.postMessage = (message) => {
          if (this.closed) throw new Error("the channel is closed");
          const posted = JSON.parse(JSON.stringify(message));
          tab.fx.push({ op: "post", message: posted });
          tab.world.post(tab, this, posted);
        };
        this.close = () => {
          this.closed = true;
          tab.fx.push({ op: "close_channel" });
        };
        tab.channel = this;
        tab.fx.push({ op: "open_channel", name: channelName });
      };
    }
    const ctx = loadPageScripts([path.join(PAGE_JS, "multi_task.js")], globals);
    ctx.window.AIIA_I18N = {
      t: (key) => (tab.config.translation !== null && key === "status.configChangedReload" ? tab.config.translation : key),
    };
    ctx.window.AIIA_DEBUG = Boolean(config.debug);
    ctx._sseSharedClientId = this.config.client_id;
    ctx.fetchAndApplyTasks = (reason) => {
      tab.fx.push({ op: "read_tasks", reason });
      return new Promise((resolve) => {
        tab.world.seq += 1;
        tab.reads.push({ reason, resolve, due: clock.mono + tab.world.readMs, seq: tab.world.seq });
      });
    };
    ctx._setSseStatus = (state) => {
      tab.fx.push({ op: "status", state });
    };
    ctx._showToast = (message) => {
      tab.fx.push({ op: "toast", message });
    };
    this.fx.length = 0;
    return ctx;
  }

  get document() {
    return this.ctx.document;
  }

  snapshot() {
    return JSON.parse(
      JSON.stringify(
        vm.runInContext(
          `({
            sse_connected: _sseConnected,
            source: _sseSource ? _sseSource.__id : null,
            reconnect_delay_ms: _sseReconnectDelay,
            opened_at_ms: _sseOpenedAtMs,
            poll_backoff_ms: tasksPollBackoffMs,
            timers: {
              poll: !!tasksPollingTimer,
              health_check: !!window.tasksHealthCheckTimer,
              reconnect: !!_sseReconnectTimer,
              debounce: !!_sseDebounceTimer,
              election: !!_sseSharedElectionTimer,
              watchdog: !!_sseSharedWatchdogTimer,
              heartbeat: !!_sseSharedLeaderHeartbeatTimer,
            },
            channel: !!_sseSharedChannel,
            is_leader: _sseSharedIsLeader,
            leader_id: _sseSharedLeaderId,
            leader_seen_at_ms: _sseSharedLeaderSeenAtMs,
            last_event_id: _lastEventId,
            listeners_installed: tasksPollVisibilityHandlerInstalled,
            snapshot_loaded: !!hasLoadedTaskSnapshot,
          })`,
          this.ctx,
        ),
      ),
    );
  }

  latestSource() {
    for (let i = this.sources.length - 1; i >= 0; i -= 1) {
      if (this.ctx._sseSource === this.sources[i]) return this.sources[i];
    }
    return this.sources[this.sources.length - 1] || null;
  }

  sourceById(id) {
    return this.sources.find((source) => source.__id === id) || null;
  }

  // Run one input against the page. `input` has the shape that the Rust `Input` reads.
  async apply(input, exact = {}) {
    const ctx = this.ctx;
    this.fx.length = 0;
    this.randomUsed = 0;
    this.randomNext = typeof input.random === "number" ? input.random : null;
    ctx.tasksPollAbortController = { abort: () => this.fx.push({ op: "abort_read" }) };
    const at = this.world.clock.wall();
    const recorded = { ...input };
    switch (input.kind) {
      case "start_polling":
        ctx.startTasksPolling();
        break;
      case "stop_polling":
        ctx.stopTasksPolling(input.keep_sse ? { keepSse: true } : undefined);
        break;
      case "start_health_check":
        ctx.startTasksHealthCheck();
        break;
      case "stop_health_check":
        ctx.stopTasksHealthCheck();
        break;
      case "refresh_tasks_list":
        ctx.refreshTasksList();
        break;
      case "read_done": {
        const index = exact.read
          ? this.reads.indexOf(exact.read)
          : this.reads.findIndex((read) => read.reason === input.reason);
        if (index < 0) throw new Error(`no pending read of ${input.reason} in tab ${this.name}`);
        const [read] = this.reads.splice(index, 1);
        read.resolve(input.ok);
        break;
      }
      case "timer":
        throw new Error("timers are fired by the world");
      case "sse_open": {
        const source = this.sourceById(input.source);
        source.onopen({ type: "open" });
        break;
      }
      case "sse_event": {
        const source = this.sourceById(input.source);
        const event = { type: input.name, data: input.data, lastEventId: input.last_event_id };
        for (const fn of source.listeners[input.name] || []) fn.call(source, event);
        break;
      }
      case "sse_error": {
        const source = this.sourceById(input.source);
        source.onerror({ type: "error" });
        break;
      }
      case "channel_message":
        this.channel.onmessage({ data: input.message });
        break;
      case "visibility":
        this.document.hidden = input.hidden;
        for (const l of this.listeners) if (l.target === "document" && l.type === "visibilitychange") l.fn({});
        break;
      case "before_unload":
        for (const l of this.listeners) if (l.type === "beforeunload") l.fn({});
        break;
      case "online":
        for (const l of this.listeners) if (l.type === "online") l.fn({});
        break;
      case "page_show":
        for (const l of this.listeners) if (l.type === "pageshow") l.fn({ persisted: input.persisted });
        break;
      case "snapshot_loaded":
        ctx.hasLoadedTaskSnapshot = true;
        break;
      case "suppress_config_echo":
        if ("ms" in input) ctx.window.suppressLocalConfigChangedEcho(input.ms);
        else ctx.window.suppressLocalConfigChangedEcho();
        break;
      default:
        throw new Error(`unknown input ${input.kind}`);
    }
    for (let i = 0; i < 12; i += 1) await Promise.resolve();
    if (this.randomUsed > 1) throw new Error("Math.random was used more than once in one step");
    if (this.randomUsed === 0 && "random" in recorded) delete recorded.random;
    this.steps.push({ at, input: recorded, effects: this.fx.map((effect) => ({ ...effect })), state: this.stateChanges() });
  }

  stateChanges() {
    const now = flatten(this.snapshot());
    const delta = changes(this.previous, now);
    this.previous = now;
    return delta;
  }

  // The page-visible side of a timer that the world fires.
  async fireTimer(timer) {
    this.fx.length = 0;
    this.randomUsed = 0;
    this.randomNext = null;
    this.ctx.tasksPollAbortController = { abort: () => this.fx.push({ op: "abort_read" }) };
    const at = this.world.clock.wall();
    timer.fn();
    for (let i = 0; i < 12; i += 1) await Promise.resolve();
    this.steps.push({
      at,
      input: { kind: "timer", timer: timer.name },
      effects: this.fx.map((effect) => ({ ...effect })),
      state: this.stateChanges(),
    });
  }

  trace() {
    return { config: this.config, initial: this.initial, steps: this.steps };
  }
}

// What a recorder script may contain, in time order:
//
//   { at, tab, input }                  call the page with a Rust-shaped input
//   { at, tab, sse: "open" }            the latest stream of the tab opens
//   { at, tab, sse: "error" }           the latest stream of the tab fails
//   { at, tab, sse: "event", name, data, id }
//                                       the latest stream of the tab delivers an event
//                                       (`source: n` picks the stream n instead, for a late event
//                                       of a stream that was closed; `optional: true` skips the
//                                       step when the tab has no stream)
//   { at, skew }                        the wall clock jumps by `skew` ms (timers are not moved)
//   { at, foreign: message, to }        a message from a tab that is not in the world
//   { at, until }                       only run due timers and deliveries
//
// Between scripted steps the world runs due timers, message deliveries and list reads, in time
// order. A list read finishes `readMs` after it started, with the next outcome of the tab's
// `reads` list (the last one repeats; the default is success). A channel message arrives `latency`
// ms after it was posted.
export class World {
  constructor({ latency = 0, readMs = 20 } = {}) {
    this.clock = new Clock();
    this.latency = latency;
    this.readMs = readMs;
    this.tabs = new Map();
    this.deliveries = [];
    this.pendingReads = [];
    this.seq = 0;
  }

  addTab(name, config) {
    const tab = new Tab(this, name, config);
    this.tabs.set(name, tab);
    return tab;
  }

  post(sender, channel, message) {
    for (const tab of this.tabs.values()) {
      if (tab === sender || !tab.channel || tab.channel.closed) continue;
      this.seq += 1;
      this.deliveries.push({ due: this.clock.mono + this.latency, seq: this.seq, tab, channel: tab.channel, message: JSON.parse(JSON.stringify(message)) });
    }
  }

  nextRead() {
    let best = null;
    for (const tab of this.tabs.values()) {
      if (!tab.autoReads) continue;
      for (const read of tab.reads) {
        if (!best || read.due < best.read.due || (read.due === best.read.due && read.seq < best.read.seq)) best = { tab, read };
      }
    }
    return best;
  }

  // Run everything that is due up to and including `time` (monotonic ms).
  async runUntil(time, randomFor) {
    for (;;) {
      const timer = this.clock.next();
      const delivery = this.deliveries.reduce((best, d) => (!best || d.due < best.due || (d.due === best.due && d.seq < best.seq) ? d : best), null);
      const read = this.nextRead();
      const candidates = [];
      if (timer) candidates.push({ due: timer.due, rank: 0, kind: "timer", item: timer });
      if (delivery) candidates.push({ due: delivery.due, rank: 1, kind: "delivery", item: delivery });
      if (read) candidates.push({ due: read.read.due, rank: 2, kind: "read", item: read });
      candidates.sort((a, b) => a.due - b.due || a.rank - b.rank);
      const first = candidates[0];
      if (!first || first.due > time) break;
      this.clock.mono = Math.max(this.clock.mono, first.due);
      if (first.kind === "timer") {
        this.clock.take(first.item);
        await first.item.tab.fireTimer(first.item);
      } else if (first.kind === "delivery") {
        this.deliveries = this.deliveries.filter((d) => d !== first.item);
        const { tab, channel, message } = first.item;
        if (!channel.closed && tab.channel === channel) await tab.apply({ kind: "channel_message", message });
      } else {
        const { tab, read } = first.item;
        const outcomes = tab.readOutcomes;
        const ok = outcomes.length === 0 ? true : outcomes[Math.min(tab.readCount, outcomes.length - 1)];
        tab.readCount += 1;
        const random = ok ? undefined : randomFor();
        await tab.apply({ kind: "read_done", reason: read.reason, ok, ...(random === undefined ? {} : { random }) }, { read });
      }
    }
    this.clock.mono = Math.max(this.clock.mono, time);
  }

  async run(steps, randomFor = () => 0.5) {
    for (const step of steps) {
      await this.runUntil(step.at, randomFor);
      this.clock.mono = Math.max(this.clock.mono, step.at);
      if (step.skew !== undefined) this.clock.skew += step.skew;
      if (step.until !== undefined) continue;
      const tab = step.tab ? this.tabs.get(step.tab) : null;
      if (step.input) {
        await tab.apply(step.input);
      } else if (step.sse) {
        const source = step.source !== undefined ? tab.sourceById(step.source) : tab.latestSource();
        if (!source) {
          if (step.optional) continue;
          throw new Error(`tab ${step.tab} has no stream`);
        }
        if (step.sse === "open") await tab.apply({ kind: "sse_open", source: source.__id });
        else if (step.sse === "error") await tab.apply({ kind: "sse_error", source: source.__id });
        else if (step.sse === "event") {
          await tab.apply({ kind: "sse_event", source: source.__id, name: step.name, data: step.data, last_event_id: step.id ?? "" });
        } else throw new Error(`unknown sse step ${step.sse}`);
      } else if (step.foreign !== undefined) {
        if (step.to) {
          const target = this.tabs.get(step.to);
          if (target.channel && !target.channel.closed) await target.apply({ kind: "channel_message", message: step.foreign });
        } else {
          for (const target of this.tabs.values()) {
            if (target.channel && !target.channel.closed) await target.apply({ kind: "channel_message", message: step.foreign });
          }
        }
      }
    }
  }

  traces() {
    const out = {};
    for (const [name, tab] of this.tabs) out[name] = tab.trace();
    return out;
  }
}
