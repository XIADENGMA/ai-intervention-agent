// Records the inputs of the Python page tests of notifications and sound, on the real
// `notification-manager.js` and `testNotification` of `app.js`.
//
// `ui_notify.mjs` and `ui_notify_rules.mjs` already hold the large input spaces. This recorder
// runs the exact inputs of 12 Python test files that read those scripts, so that each case of a
// file has its input in a recording that the Rust page replays:
//
//   test_the_test_notification_says_what_happened_r1070.py
//   test_new_task_notification_summary_r831.py        (the part that runs notifyNewTasks)
//   test_new_task_notification_language_r822.py
//   test_notification_fallback_survives_page_order_r884.py
//   test_custom_sound_works_under_the_pages_csp_r1022.py
//   test_custom_sound_takes_m4a_as_browsers_report_it_r963.py
//   test_a_locked_audio_gives_up_and_unlocks_r1035.py
//   test_notification_electron_webview_fallback_r714.py
//   test_notify_new_tasks_background_desktop.py
//
// `scenarios` are played by `crates/aiia-ui/tests/vectors_ui_notify.rs` on the doubles of the
// port. `rules` are replayed by `crates/aiia-ui-core/tests/vectors_ui_gap_page_b_rules.rs`.
//
// Output: contract/vectors/ui_gap_page_b.json.
//
//     node tools/golden/js/ui_gap_page_b.mjs

import vm from "node:vm";

import { DEFAULTS, makeWorld, play as playScenario } from "./_notify_world.mjs";
import { writeVectors } from "./_util.mjs";

const SOUND_KEY = "aiia.notif.customSound.v1";
const START = 1_700_000_000_000;

// The page tests use a translator that answers `<<key|params>>`. These texts make the world's
// translator answer the same, so the words in a trace are the words that the Python tests read.
const ECHO = {
  "notify.newTask": '<<notify.newTask|{"id":"{id}"}>>',
  "page.noContent.newTasks": '<<page.noContent.newTasks|{"count":{count}}>>',
  "status.notifFallbackPermDenied": "<<status.notifFallbackPermDenied|{}>>",
  "status.notifFallbackPermDefault": "<<status.notifFallbackPermDefault|{}>>",
  "status.notifFallbackPermDisabled": "<<status.notifFallbackPermDisabled|{}>>",
  "status.notifFallbackUnsupported": "<<status.notifFallbackUnsupported|{}>>",
  "status.notifFallbackInsecure": "<<status.notifFallbackInsecure|{}>>",
  "notify.titleFlash": "<<notify.titleFlash|{}>>",
  "status.testNotifyTitle": "<<status.testNotifyTitle>>",
  "status.testNotifyBody": "<<status.testNotifyBody>>",
  "status.testNotifySent": "<<status.testNotifySent>>",
  "status.testNotifyNotShown": "<<status.testNotifyNotShown>>",
  "status.testNotifyFailed": "<<status.testNotifyFailed>>",
};

// What the Python harness calls `AWAY`, `VISIBLE` and the translator that has no entry.
const AWAY = { away: "hidden", texts: ECHO };
const VISIBLE = { away: "no", texts: ECHO };
const NO_ENTRY = {};
const EMPTY_ANSWER = Object.fromEntries(Object.keys(ECHO).map((key) => [key, ""]));

const scenarios = [];
const add = (name, spec, steps) => {
  if (scenarios.some((scenario) => scenario.name === name)) throw new Error(`two scenarios: ${name}`);
  scenarios.push({ name, spec, steps });
};

const adv = (ms) => ({ op: "advance", ms });
// Three sounds that are given up in the same millisecond write the log in an order of their own.
const advTogether = (ms) => ({ op: "advance", ms, unordered: true });
const init = { op: "init" };
const click = { op: "fire", type: "click" };
const config = (values) => ({ op: "config", config: values });
const world = (set) => ({ op: "world", set });
const send = (title = "T", message = "M", options) => ({
  op: "send",
  title,
  message,
  ...(options === undefined ? {} : { options }),
  unordered: true,
});
const newTasks = (count, ids, summary) => ({ op: "new_tasks", count, ids, summary, unordered: true });
const test = { op: "test", unordered: true };
const play = (name) => (name === undefined ? { op: "play", unordered: true } : { op: "play", name, unordered: true });
const save = (file) => ({ op: "save_sound", file });

// ---- r1070: what the test button says, in the twelve situations --------------------------------

const SITUATIONS = [
  ["delivered", { notification: "granted" }, []],
  ["denied", { notification: "denied" }, []],
  ["not_asked", { notification: "default", prompt: "default" }, []],
  ["not_asked_by_setting", { notification: "default" }, [config({ autoRequestPermission: false })]],
  ["insecure_page", { notification: "granted", secure: false }, []],
  ["unsupported", { notification: null }, []],
  ["system_refuses", { notification: "granted", serviceWorker: false, openError: "refused" }, []],
  ["master_switch_off", { notification: "granted" }, [config({ enabled: false })]],
  ["desktop_off_sound_plays", { notification: "granted" }, [config({ webEnabled: false })]],
  [
    "desktop_off_sound_fails",
    { notification: "granted", audio: "suspended", resume: "stays" },
    [config({ webEnabled: false })],
  ],
  ["everything_off", { notification: "granted" }, [config({ webEnabled: false, soundEnabled: false })]],
];
for (const [name, spec, before] of SITUATIONS) {
  const base = { ...AWAY, ...spec };
  add(`r1070/${name}/answer`, base, [...before, init, send("T", "M"), adv(7000)]);
  add(`r1070/${name}/button`, base, [...before, init, test, adv(7000)]);
}
// A missing translation gives a reason and no raw key, and the buttons use the generic words.
add("r1070/denied_without_texts/answer", { away: "hidden", notification: "denied", texts: NO_ENTRY }, [
  init,
  send("T", "M"),
  adv(7000),
]);
add("r1070/denied_without_texts/button", { away: "hidden", notification: "denied", texts: NO_ENTRY }, [
  init,
  test,
  adv(7000),
]);
// A reason from an earlier call does not leak into a later one.
add("r1070/reason_does_not_leak", { ...AWAY, notification: "granted", secure: false }, [
  init,
  send("A", "a"),
  adv(7000),
  config({ enabled: false }),
  send("B", "b"),
  adv(7000),
]);

// ---- r831 and r822: what a notification for new tasks says -------------------------------------

const QUESTION = "请确认是否可以删除迁移文件？";
const nt = (name, spec, count, ids, summary) =>
  add(`r831/${name}`, spec, [init, newTasks(count, ids, summary), adv(7000)]);

nt("words_are_the_words", AWAY, 1, [], QUESTION);
nt("words_are_not_translated", AWAY, 1, [], "page.noContent.newTasks");
nt("words_beat_the_named_sentence", AWAY, 1, ["task-a"], QUESTION);
add("r831/words_through_dispatch", AWAY, [
  init,
  { op: "dispatch_new_tasks", count: 1, ids: [], summary: QUESTION },
  adv(7000),
]);
nt("words_without_translations", { away: "hidden", texts: NO_ENTRY }, 1, [], QUESTION);

const WHITE_SPACE = [
  "line one\nline two",
  "line one\n\n\n  line two",
  "  padded  ",
  "tab\tseparated\t\twords",
  "windows\r\nline breaks",
  "no\u00a0break\u2003space",
  `${QUESTION}\n\n选项 A / B`,
  "- item one\n- item two",
  "a  b   c",
];
WHITE_SPACE.forEach((summary, index) => nt(`white_space_${index}`, AWAY, 1, [], summary));

const CUTS = [
  ["x".repeat(99)],
  ["x".repeat(100)],
  ["a".repeat(60) + "b".repeat(41)],
  [("ab" + "\n".repeat(4)).repeat(50)],
  ["abc" + "\n".repeat(90) + "def" + "\n".repeat(4)],
  ["abc" + "\n".repeat(90) + "def" + "\n".repeat(3)],
  ["😀".repeat(99)],
  ["😀".repeat(101)],
  ["确".repeat(150)],
];
CUTS.forEach(([summary], index) => nt(`cut_${index}`, AWAY, 1, [], summary));

// A summary that says nothing falls back to the count, or to the named sentence.
const BLANKS = [
  null,
  "",
  "   ",
  "\n\t \n",
  "\u00a0\u2003",
  " ".repeat(150),
  "\n".repeat(100),
  5,
  true,
  {},
  [],
  ["x"],
  { a: 1 },
];
BLANKS.forEach((summary, index) => {
  nt(`blank_${index}`, AWAY, 1, [], summary);
});
[null, "", "  ", 5, {}].forEach((summary, index) => nt(`blank_named_${index}`, AWAY, 1, ["task-a"], summary));
add("r831/no_summary_key", AWAY, [
  init,
  { op: "new_tasks", count: 1, ids: [], unordered: true },
  adv(7000),
  { op: "new_tasks", count: 1, ids: ["task-a"], unordered: true },
  adv(7000),
  { op: "new_tasks", count: 2, ids: [], unordered: true },
  adv(7000),
]);
nt("no_summary_without_translations", { away: "hidden", texts: NO_ENTRY }, 1, [], "  ");
nt("several_count_whatever_the_summary_says", AWAY, 2, [], QUESTION);
nt("three_with_ids", AWAY, 3, ["a", "b", "c"], QUESTION);
nt("count_zero", AWAY, 0, [], QUESTION);
add("r831/count_missing", AWAY, [
  init,
  { op: "new_tasks", ids: [], summary: QUESTION, unordered: true },
  adv(7000),
]);
nt("visible_page_gets_the_hint", VISIBLE, 1, [], QUESTION);
nt("insecure_words", { ...AWAY, secure: false }, 1, [], QUESTION);
nt("insecure_named", { ...AWAY, secure: false }, 1, ["task-a"], undefined);
add("r831/settings_test_on_insecure_visible_page", { ...VISIBLE, secure: false }, [
  init,
  send("Settings Test", "Everything works"),
  adv(7000),
]);

// r822: the words of the page language, and the English ones when there is no entry.
const ONE_NAMED = () => [init, newTasks(1, ["task-a"], undefined), adv(7000)];
add("r822/several_translated", AWAY, [init, newTasks(2, [], undefined), adv(7000)]);
add("r822/one_named_translated", AWAY, ONE_NAMED());
add("r822/one_without_id_is_counted", AWAY, [init, newTasks(1, [], undefined), adv(7000)]);
add("r822/several_english", { away: "hidden", texts: NO_ENTRY }, [init, newTasks(2, [], undefined), adv(7000)]);
add("r822/named_english", { away: "hidden", texts: NO_ENTRY }, ONE_NAMED());
add("r822/one_english", { away: "hidden", texts: NO_ENTRY }, [init, newTasks(1, [], undefined), adv(7000)]);
add("r822/several_empty_answer", { away: "hidden", texts: EMPTY_ANSWER }, [init, newTasks(2, [], undefined), adv(7000)]);
add("r822/named_empty_answer", { away: "hidden", texts: EMPTY_ANSWER }, ONE_NAMED());
add("r822/visible_gets_the_hint", VISIBLE, [init, newTasks(2, [], undefined), adv(7000)]);
add("r822/insecure_named", { ...AWAY, secure: false }, ONE_NAMED());
add("r822/insecure_several", { ...AWAY, secure: false }, [init, newTasks(2, [], undefined), adv(7000)]);
add("r822/insecure_named_without_translations", { away: "hidden", texts: NO_ENTRY, secure: false }, ONE_NAMED());
add("r822/plain_test_on_insecure_visible_page", { ...VISIBLE, secure: false }, [
  init,
  send("Settings Test", "Everything works"),
  adv(7000),
]);

// ---- r1035 and the background page of `notifyNewTasks` -----------------------------------------

const GONE = { away: "hidden", texts: ECHO, notification: "granted" };
add("background/hidden_page_gets_a_system_notification", GONE, [init, newTasks(undefined, ["task-a"], undefined), adv(7000)]);
add("background/unfocused_visible_page_gets_one", { ...GONE, away: "blurred" }, [
  init,
  newTasks(undefined, ["task-a"], undefined),
  adv(7000),
]);
add("background/focused_page_keeps_the_hint", { ...GONE, away: "no" }, [
  init,
  newTasks(undefined, ["task-a"], undefined),
  adv(7000),
]);

const LOCKED = { audio: "suspended", resume: "hangs" };
add("r1035/locked_gives_up_after_a_third_of_a_second", LOCKED, [init, play(), adv(299), adv(1), adv(1000)]);
add("r1035/unused_page_is_not_asked_to_resume", { ...LOCKED, activation: { active: false, been: false } }, [
  init,
  play(),
  adv(1000),
]);
add("r1035/used_page_is_asked_to_resume", { ...LOCKED, activation: { active: false, been: true } }, [
  init,
  play(),
  adv(299),
  adv(1),
  adv(1000),
]);
add("r1035/first_click_unlocks_the_next_sound", { ...LOCKED, resume: "runs", activation: { active: false, been: false } }, [
  init,
  play(),
  adv(10),
  world({ activation: { active: true, been: true } }),
  click,
  adv(10),
  play(),
  adv(1000),
]);
add("r1035/sounds_given_up_do_not_play_together_at_the_click", LOCKED, [
  init,
  play(),
  play(),
  play(),
  advTogether(299),
  advTogether(1),
  world({ resume: "runs" }),
  click,
  adv(1000),
]);
add("r1035/wakes_in_time", { audio: "suspended", resume: "runs" }, [init, play(), adv(1000)]);
add("r1035/running_plays_at_once", { audio: "running" }, [init, play(), adv(1000)]);
add("r1035/interrupted_is_resumed", { audio: "interrupted", resume: "runs" }, [init, play(), adv(1000)]);
add("r1035/refused_resume_uses_the_element", { audio: "suspended", resume: "throws" }, [init, play(), adv(1000)]);
// The synth buffer is the way out when no sound was decoded and the context runs. On a locked
// context nothing is started, because the buffer would play at the unlock and long after the request.
add("r1035/the_fallback_plays_its_buffer_on_a_running_context", { audio: "running", decode: [{ fails: "undecodable" }] }, [init, play(), adv(1000)]);
add("r1035/a_refused_resume_leaves_nothing_held_for_the_unlock", { audio: "suspended", resume: "throws" }, [
  init,
  play(),
  adv(1000),
  click,
  adv(10),
  adv(1000),
]);
add("r1035/first_click_installs_and_removes_the_handlers", { audio: "suspended", resume: "runs" }, [
  init,
  click,
  adv(10),
  play(),
  adv(1000),
]);
add("r1035/a_key_that_does_not_count_keeps_the_handlers", { audio: "suspended", resume: "stays" }, [
  init,
  { op: "fire", type: "keydown" },
  adv(10),
  world({ resume: "runs" }),
  { op: "fire", type: "keydown" },
  adv(10),
]);
add("r1035/a_resume_that_stays_locked_keeps_the_handlers", { audio: "suspended", resume: "stays" }, [
  init,
  click,
  adv(10),
  world({ resume: "runs" }),
  click,
  adv(10),
]);
add("r1035/a_context_that_stops_is_unlocked_by_the_next_touch", { audio: "suspended", resume: "runs" }, [
  init,
  click,
  adv(10),
  { op: "audio_state", value: "interrupted" },
  adv(10),
  { op: "fire", type: "touchend" },
  adv(10),
]);
add("r1035/running_audio_adds_no_handlers", { audio: "running" }, [init, adv(10)]);

// ---- r1022 and r963: the custom sound -----------------------------------------------------------

// The bytes of `_wav(extra)` in the Python test: the payload has every byte value, and its length
// mod 3 decides how much padding the base64 text has.
const wavBytes = (extra = 0) => {
  const payload = Buffer.alloc(200 + extra);
  for (let i = 0; i < payload.length; i += 1) payload[i] = (i * 37) % 256;
  const header = Buffer.alloc(8);
  header.write("RIFF", 0, "ascii");
  header.writeUInt32LE(36 + payload.length, 4);
  return Buffer.concat([header, Buffer.from("WAVEfmt ", "ascii"), payload]);
};
const dataUri = (bytes, mime = "audio/wav") => `data:${mime};base64,${bytes.toString("base64")}`;
const file = (bytes, name = "chime.wav", type = "audio/wav") => ({ name, type, size: bytes.length, dataUri: dataUri(bytes) });
const record = (uri) =>
  JSON.stringify({ name: "chime.wav", mime: "audio/wav", size: 1, uploadedAt: 1, dataUri: uri });
const decodeOk = { decode: [{ seconds: 1.5 }] };
const PAGE = { away: "no", texts: ECHO, notification: "granted" };

add("r1022/wav_is_taken", { ...PAGE, ...decodeOk }, [init, save(file(wavBytes())), adv(10), { op: "meta" }]);
[0, 1, 2].forEach((extra) =>
  add(`r1022/upload_decodes_the_exact_bytes_${extra}`, { ...PAGE, ...decodeOk }, [init, save(file(wavBytes(extra))), adv(10)]),
);
add("r1022/too_long_is_refused_before_anything_is_kept", { ...PAGE, decode: [{ seconds: 31 }] }, [
  init,
  save(file(wavBytes())),
  adv(10),
  { op: "meta" },
]);
add("r1022/longest_is_taken", { ...PAGE, decode: [{ seconds: 30 }] }, [init, save(file(wavBytes())), adv(10), { op: "meta" }]);
add("r1022/not_audio_is_refused_and_nothing_is_kept", { ...PAGE, decode: [{ seconds: 1.5 }, { fails: "EncodingError: Unable to decode audio data" }] }, [
  init,
  save(file(Buffer.from("this is not audio at all"))),
  adv(10),
  { op: "meta" },
]);
[0, 1, 2].forEach((extra) =>
  add(
    `r1022/stored_sound_decodes_the_exact_bytes_${extra}`,
    { ...PAGE, ...decodeOk, storage: { [SOUND_KEY]: record(dataUri(wavBytes(extra))) } },
    [init, adv(10), { op: "meta" }],
  ),
);
const STORED_TEXTS = [
  ["nonsense", "nonsense"],
  ["bad_base64", "data:audio/wav;base64,@@@@"],
  ["not_declared_base64", "data:audio/wav,RIFF"],
  ["not_audio", "data:audio/wav;base64,AAAA"],
  ["no_base64_flag", `data:audio/wav,${wavBytes().toString("base64")}`],
  ["no_data_scheme", `audio/wav;base64,${wavBytes().toString("base64")}`],
  ["no_data_scheme_text", `text/plain;base64,${wavBytes().toString("base64")}`],
];
STORED_TEXTS.forEach(([name, uri]) =>
  add(
    `r1022/stored_${name}_is_no_sound`,
    { ...PAGE, decode: [{ seconds: 1.5 }, { fails: "EncodingError: Unable to decode audio data" }], storage: { [SOUND_KEY]: record(uri) } },
    [init, adv(10), { op: "meta" }, play(), adv(1000)],
  ),
);

const withCustom = { ...PAGE, ...decodeOk, storage: { [SOUND_KEY]: record(dataUri(wavBytes())) } };
add("r1022/new_task_plays_the_custom_sound", withCustom, [init, adv(10), newTasks(1, ["t-1"], "hello"), adv(1000)]);
add("r1022/several_new_tasks_make_one_sound", withCustom, [init, adv(10), newTasks(3, ["t-1"], "hello"), adv(1000)]);
add("r1022/new_task_without_custom_plays_the_built_in", { ...PAGE, ...decodeOk }, [
  init,
  adv(10),
  newTasks(1, ["t-1"], "hello"),
  adv(1000),
]);
for (const [name, values] of [
  ["sound_disabled", { soundEnabled: false }],
  ["muted", { soundMute: true }],
  ["all_disabled", { enabled: false }],
]) {
  add(`r1022/${name}_stays_silent`, withCustom, [config(values), init, adv(10), newTasks(1, ["t-1"], "hello"), adv(1000)]);
}
add("r1022/ordinary_notification_plays_the_custom_sound", withCustom, [init, adv(10), send("title", "message", {}), adv(1000)]);
add("r1022/built_in_by_name_still_plays", withCustom, [init, adv(10), play("default"), adv(1000)]);
add("r1022/uploaded_sound_is_what_a_new_task_plays", { ...PAGE, ...decodeOk }, [
  init,
  adv(10),
  save(file(wavBytes())),
  adv(10),
  newTasks(1, ["t-1"], "hello"),
  adv(1000),
]);
add("r1022/removed_sound_brings_the_built_in_back", { ...PAGE, ...decodeOk }, [
  init,
  adv(10),
  save(file(wavBytes())),
  adv(10),
  { op: "clear_sound" },
  newTasks(1, ["t-1"], "hello"),
  adv(1000),
  { op: "meta" },
]);

// r963: the type that each browser reports for a file, then the files that stay refused.
const small = (name, type, size = 20_000) => ({ name, type, size, dataUri: "data:audio/wav;base64,AAAA" });
const ACCEPTED = [
  small("chime.m4a", "audio/x-m4a"),
  small("chime.m4a", "audio/mp4"),
  small("chime.m4a", "audio/m4a"),
  small("chime.m4a", "video/mp4"),
  small("CHIME.M4A", ""),
  small("chime.flac", "audio/flac"),
  small("chime.flac", "audio/x-flac"),
  small("chime.wav", "audio/wav"),
  small("chime.wav", "audio/x-wav"),
  small("chime.wav", "audio/vnd.wave"),
  small("voice memo", "audio/x-m4a"),
  small("take", "audio/x-flac"),
  small("chime.mp3", "audio/mpeg"),
  small("chime.ogg", "audio/ogg"),
];
const REFUSED = [
  small("notes.txt", "text/plain"),
  small("chime.m4a.exe", "application/x-msdownload"),
  small("chime", ""),
  small("photo.png", "image/png"),
  small("movie.mp4", "video/mp4"),
  small(".m4a", ""),
];
const LIMIT = 700 * 1024;
add("r963/each_browser_reports_its_own_type", { ...PAGE, ...decodeOk }, [init, ...ACCEPTED.map(save), adv(10)]);
add("r963/other_files_are_refused", { ...PAGE, ...decodeOk }, [init, ...REFUSED.map(save), adv(10), { op: "meta" }]);
add("r963/the_size_limit_still_applies", { ...PAGE, ...decodeOk }, [
  init,
  save(small("chime.mp3", "audio/mpeg", LIMIT + 1)),
  save(small("chime.mp3", "audio/mpeg", LIMIT)),
  adv(10),
]);

// ---- r714: the embedded webview of Electron ----------------------------------------------------

const ELECTRON = "Mozilla/5.0 (Macintosh) AppleWebKit/537.36 Chrome/120.0 Electron/28.0.0 Safari/537.36";
add("r714/electron_skips_the_service_worker", { ...PAGE, away: "no", userAgent: ELECTRON }, [init, adv(10), send("T", "M"), adv(7000)]);
add("r714/other_browsers_use_the_service_worker", { ...PAGE, away: "no" }, [init, adv(10), send("T", "M"), adv(7000)]);
add("r714/dropped_notification_falls_back_to_the_page", { ...PAGE, swListing: "dropped" }, [init, adv(10), send("T", "M"), adv(7000)]);
add("r714/listing_that_throws_counts_as_shown", { ...PAGE, swListing: "throws" }, [init, adv(10), send("T", "M"), adv(7000)]);

// ---- the rules that a recorded scenario cannot reach --------------------------------------------

const rules = {};
const rulesWorld = makeWorld();

const entry = (type, success, hint, reason) => {
  const item = { type, success };
  if (hint !== undefined) item.hint = hint;
  if (reason !== undefined) item.reason = reason;
  return item;
};
const describeLists = [
  [entry("web", true), entry("sound", true)],
  [entry("web", true), entry("sound", false)],
  [entry("web", true)],
  [entry("sound", true)],
  [entry("sound", false)],
  [entry("web", false), entry("sound", true)],
  [entry("web", false, "why"), entry("sound", true)],
  [entry("web", false, undefined, "x")],
  [],
  [entry("web", false, "blocked"), entry("sound", true)],
  [entry("sound", true), entry("web", false, "late")],
];
rules.describe = describeLists.map((results) => ({ results, want: rulesWorld.manager.describeTestResult(results) }));

const summaryInputs = [
  QUESTION,
  "page.noContent.newTasks",
  ...WHITE_SPACE,
  ...CUTS.map(([summary]) => summary),
  "",
  "   ",
  "\n\t \n",
  "\u00a0\u2003",
  " ".repeat(150),
  "\n".repeat(100),
];
const summarize = vm.runInContext("NotificationManager", rulesWorld.context);
rules.summarize = summaryInputs.map((raw) => ({ raw, want: summarize.summarizeNewTask(raw) }));

const agents = [
  ELECTRON,
  "Mozilla/5.0 Chrome/120.0 Safari/537.36",
  "Electron/28.0.0",
  "node",
  "Mozilla/5.0 (fake)",
  "MyElectron/1.0",
  "electron/1.0",
  "",
];
rules.electron = agents.map((agent) => ({ agent, want: makeWorld({ userAgent: agent }).manager.isElectronHost() }));

// ---- record -----------------------------------------------------------------------------------

const recorded = [];
for (const scenario of scenarios) {
  recorded.push({ ...scenario, lines: await playScenario(scenario) });
}

writeVectors("ui_gap_page_b", {
  source:
    "src/ai_intervention_agent/static/js/notification-manager.js, and testNotification in app.js, in the fake browser of _notify_world.mjs",
  defaults: DEFAULTS,
  start: START,
  scenarios: recorded,
  rules,
});
