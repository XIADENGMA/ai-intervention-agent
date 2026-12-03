// Records `notification-manager.js` and `testNotification` of `app.js`.
//
// Each scenario loads the real scripts into a fresh fake browser (`_notify_world.mjs`), plays a
// list of steps against it, and keeps the lines that the browser saw after each step. The Rust
// replay is `crates/aiia-ui/tests/vectors_ui_notify.rs`: it plays the same steps on the doubles of
// the port and the lines must be equal.
//
// A step that starts two flows at once (`send` plays the web channel and the sound together) has
// `unordered: true`. A JavaScript `await` takes more turns of the microtask queue than a Rust
// `await` does, so the lines of the two flows come in another order inside one millisecond. The
// replay compares the lines of such a step sorted by time and text, on both sides, and it reads
// the log of fallback events as a set.
//
// Output: contract/vectors/ui_notify.json.gz.
//
//     node tools/golden/js/ui_notify.mjs

import { DEFAULTS, play as playScenario } from "./_notify_world.mjs";
import { rng, writeVectors } from "./_util.mjs";

const SOUND_KEY = "aiia.notif.customSound.v1";
const LOG_KEY = "ai-intervention-fallback-events";
const DAY = 24 * 60 * 60 * 1000;
const START = 1_700_000_000_000;

const TEXTS = {
  "notify.newTask": "New question {id}",
  "page.noContent.newTasks": "{count} new questions",
  "status.notifFallbackPermDenied": "Notifications are blocked for this site.",
  "status.notifFallbackPermDefault": "Allow notifications to see them outside this tab.",
  "status.notifFallbackPermDisabled": "Asking for permission is turned off.",
  "status.notifFallbackUnsupported": "This browser has no notifications.",
  "status.notifFallbackInsecure": "Notifications need HTTPS.",
  "notify.titleFlash": "New: {message}",
  "status.testNotifyTitle": "Test notification",
  "status.testNotifyBody": "This is a test.",
  "status.testNotifySent": "Test sent.",
  "status.testNotifyNotShown": "The test was not shown.",
};

const CHINESE_TEXTS = {
  ...TEXTS,
  "status.notifFallbackPermDenied": "通知已被屏蔽。",
  "status.notifFallbackPermDefault": "请允许通知",
  "status.notifFallbackInsecure": "通知需要 HTTPS",
};

const scenarios = [];
const add = (name, spec, steps) => {
  if (scenarios.some((scenario) => scenario.name === name)) throw new Error(`two scenarios: ${name}`);
  scenarios.push({ name, spec, steps });
};

const adv = (ms) => ({ op: "advance", ms });
const init = { op: "init" };
const fire = (type) => ({ op: "fire", type });
const click = fire("click");
const status = { op: "status" };
const meta = { op: "meta" };
const play = (name) => (name === undefined ? { op: "play" } : { op: "play", name });
const config = (values) => ({ op: "config", config: values });
const world = (set) => ({ op: "world", set });
const send = (title = "Title", message = "Body", options) => ({
  op: "send",
  title,
  message,
  ...(options === undefined ? {} : { options }),
  unordered: true,
});
const newTasks = (count, ids, summary) => ({ op: "new_tasks", count, ids, summary });
const test = { op: "test", unordered: true };
const file = (name, type, size, dataUri, readError) => ({
  name,
  type,
  size,
  ...(dataUri === undefined ? {} : { dataUri }),
  ...(readError === undefined ? {} : { readError }),
});
const save = (chosen) => ({ op: "save_sound", file: chosen });
const wav = (bytes = 3) => `data:audio/wav;base64,${Buffer.alloc(bytes, 1).toString("base64")}`;
const record = (extra = {}) =>
  JSON.stringify({ name: "bell.wav", mime: "audio/wav", size: 1234, uploadedAt: START - 1000, dataUri: wav(), ...extra });
const events = (count, { age = 1000, size = 0, from = 0 } = {}) =>
  JSON.stringify(
    Array.from({ length: count }, (_, index) => ({
      type: "notification",
      data: { title: `old ${from + index}`, message: "x".repeat(size), reason: "permission_denied" },
      timestamp: START - age - (count - index) * 1000,
      userAgent: "ua",
      url: "https://example.test/",
    })),
  );

// ---- A. what init does ------------------------------------------------------------------------

const settled = [adv(10), status, meta];

add("init/defaults", {}, [init, ...settled, play()]);
add("init/twice_runs_once", {}, [init, init, ...settled]);
add("init/before_init_status", {}, [status, meta]);
add("init/browser_without_notifications", { notification: null }, [init, ...settled, click, send()]);
add("init/insecure_context", { secure: false }, [init, ...settled, click, send()]);
add("init/secure_flag_missing", { secure: null }, [init, ...settled, click]);
add("init/no_service_worker_api", { serviceWorker: false }, [init, ...settled]);
add("init/service_worker_register_fails", { swRegisterError: "blocked by policy" }, [init, ...settled]);
add("init/no_web_audio", { audio: null }, [init, ...settled, play(), send()]);
add("init/audio_context_throws", { audioCreateError: "too many contexts" }, [init, ...settled, play(), send()]);
add("init/default_sound_fetch_fails", { fetchError: "offline" }, [init, ...settled, play()]);
add("init/default_sound_undecodable", { decode: [{ fails: "bad data" }] }, [init, ...settled, play()]);
add("init/synth_buffer_fails_too", { fetchError: "offline", bufferError: "no buffer" }, [init, ...settled, play()]);
add("init/synth_sample_rate_44100", { fetchError: "offline", sampleRate: 44100 }, [init, ...settled, play()]);
add("init/synth_sample_rate_fraction", { fetchError: "offline", sampleRate: 22050.5 }, [init, ...settled, play()]);
add("init/context_suspended", { audio: "suspended" }, [init, ...settled, click, status]);
add("init/context_interrupted", { audio: "interrupted" }, [init, ...settled, fire("keydown"), status]);
add("init/context_closed", { audio: "closed" }, [init, ...settled, fire("touchend"), status]);
add("init/permission_granted", { notification: "granted" }, [init, ...settled, click]);
add("init/permission_denied", { notification: "denied" }, [init, ...settled, click]);
add("init/auto_request_off", {}, [config({ autoRequestPermission: false }), init, ...settled, click]);
add("init/config_before_init_disables_sound", {}, [config({ soundEnabled: false }), init, ...settled, play()]);

add("init/custom_sound_stored", { storage: { [SOUND_KEY]: record() } }, [init, ...settled, play()]);
add("init/custom_sound_odd_meta", { storage: { [SOUND_KEY]: JSON.stringify({ dataUri: wav(), size: "77" }) } }, [
  init,
  ...settled,
]);
add("init/custom_sound_undecodable", { storage: { [SOUND_KEY]: record() }, decode: [{ seconds: 0.5 }, { fails: "bad custom" }] }, [
  init,
  ...settled,
  play(),
]);
add("init/custom_sound_not_json", { storage: { [SOUND_KEY]: "not json" } }, [init, ...settled, play()]);
add("init/custom_sound_json_null", { storage: { [SOUND_KEY]: "null" } }, [init, ...settled]);
add("init/custom_sound_without_data_uri", { storage: { [SOUND_KEY]: JSON.stringify({ name: "x" }) } }, [init, ...settled]);
add(
  "init/custom_sound_not_base64",
  { storage: { [SOUND_KEY]: record({ dataUri: "data:audio/wav,AAAA" }) } },
  [init, ...settled, play()],
);
add(
  "init/custom_sound_broken_base64",
  { storage: { [SOUND_KEY]: record({ dataUri: "data:audio/wav;base64,@@@@" }) } },
  [init, ...settled, play()],
);
add("init/custom_sound_no_audio", { audio: null, storage: { [SOUND_KEY]: record() } }, [init, ...settled, play()]);
add("init/storage_blocked", { storageBlocked: true }, [init, ...settled, play()]);
add("init/after_page_title_change", { title: "" }, [init, title("Other"), ...settled]);

function title(value) {
  return { op: "title", value };
}

// ---- B. permission ----------------------------------------------------------------------------

for (const gesture of ["click", "keydown", "touchstart"]) {
  add(`permission/${gesture}_asks_once`, { prompt: "granted" }, [init, fire(gesture), adv(1), fire(gesture), status]);
}
add("permission/touchend_does_not_ask", { prompt: "granted" }, [init, fire("touchend"), fire("mousedown"), status]);
add("permission/denied_answer_removes_listeners", { prompt: "denied" }, [init, click, adv(1), click, status]);
add("permission/dismissed_prompt_asks_again", { prompt: "default" }, [init, click, adv(1), click, adv(1), status]);
add("permission/prompt_throws_asks_again", { prompt: "throws" }, [init, click, adv(1), click, status]);
add("permission/prompt_open_then_granted", { prompt: "open" }, [
  init,
  click,
  fire("keydown"),
  { op: "answer_prompt", value: "granted", unordered: true },
  status,
]);
add("permission/prompt_open_then_denied", { prompt: "open" }, [
  init,
  click,
  { op: "answer_prompt", value: "denied", unordered: true },
  click,
]);
add("permission/prompt_open_dismissed_binds_again", { prompt: "open" }, [
  init,
  click,
  { op: "answer_prompt", value: "default", unordered: true },
  click,
  status,
]);
add("permission/config_off_removes_listeners", {}, [init, config({ autoRequestPermission: false }), click, status]);
add("permission/config_on_binds_listeners", {}, [
  config({ autoRequestPermission: false }),
  init,
  config({ autoRequestPermission: true }),
  click,
  status,
]);
add("permission/config_twice_binds_once", {}, [
  init,
  config({ timeout: 4000 }),
  config({ timeout: 4000 }),
  click,
]);
add("permission/external_grant_before_click", { prompt: "denied" }, [
  init,
  { op: "permission", value: "granted" },
  click,
  status,
]);
add("permission/external_deny_in_config", { prompt: "denied" }, [
  init,
  { op: "permission", value: "denied" },
  config({ icon: "/other.png" }),
  click,
  status,
]);
add("permission/external_reset_rebinds", { notification: "granted" }, [
  init,
  { op: "permission", value: "default" },
  config({ icon: "/other.png" }),
  click,
]);
add("permission/insecure_never_binds", { secure: false }, [init, config({ timeout: 100 }), click]);
add("permission/unsupported_never_binds", { notification: null }, [init, config({ timeout: 100 }), click]);
add("permission/request_granted_already", { notification: "granted" }, [{ op: "request_permission" }, status]);
add("permission/request_denied_already", { notification: "denied" }, [{ op: "request_permission" }, status]);
add("permission/request_unsupported", { notification: null }, [{ op: "request_permission" }]);
add("permission/request_insecure", { secure: false }, [{ op: "request_permission" }]);
add("permission/request_asks", { prompt: "granted" }, [init, { op: "request_permission" }, click, status]);
add("permission/request_answered_denied", { prompt: "denied" }, [{ op: "request_permission" }, status]);
add("permission/request_dismissed", { prompt: "default" }, [{ op: "request_permission" }, status, { op: "request_permission" }]);
add("permission/request_throws", { prompt: "throws", promptMessage: "the prompt is blocked" }, [
  { op: "request_permission" },
  status,
]);
add("permission/request_waits_for_a_gesture", { prompt: "granted", activation: { active: false, been: true } }, [
  { op: "request_permission" },
  click,
  status,
]);
add("permission/request_with_active_gesture", { prompt: "granted", activation: { active: true, been: true } }, [
  { op: "request_permission" },
  status,
]);
add("permission/request_shared_by_two_callers", { prompt: "open" }, [
  { op: "request_permission" },
  { op: "request_permission" },
  { op: "answer_prompt", value: "granted", unordered: true },
  status,
]);
add("permission/request_after_open_prompt_failed_asks_again", { prompt: "open" }, [
  { op: "request_permission" },
  { op: "answer_prompt", value: "default" },
  world({ prompt: "granted" }),
  { op: "request_permission" },
  status,
]);
add("permission/request_removes_auto_listeners", { prompt: "granted" }, [
  init,
  { op: "request_permission" },
  click,
]);
add("permission/request_keeps_auto_listeners_when_dismissed", { prompt: "default" }, [
  init,
  { op: "request_permission" },
  click,
]);

// ---- C. the system notification ---------------------------------------------------------------

const granted = { notification: "granted", texts: TEXTS };

add("web/service_worker_shows", granted, [init, send("Hello", "World")]);
add("web/service_worker_before_init", granted, [send("Hello", "World"), status]);
add("web/options_tag_and_interaction", granted, [
  init,
  send("Hello", "World", { tag: "custom-tag", requireInteraction: true }),
]);
add("web/options_empty_tag", granted, [init, send("Hello", "World", { tag: "" })]);
add("web/custom_icon", granted, [init, config({ icon: "/mine.png" }), send()]);
add("web/empty_icon_uses_default_again", granted, [init, config({ icon: "" }), send()]);
add("web/listing_dropped_falls_to_page", { ...granted, swListing: "dropped" }, [init, send(), adv(5001)]);
add("web/listing_throws_counts_as_shown", { ...granted, swListing: "throws" }, [init, send()]);
add("web/listing_missing_counts_as_shown", { ...granted, swListing: "missing" }, [init, send()]);
add("web/show_fails_falls_to_page", { ...granted, swShowError: "worker crashed" }, [init, send(), adv(5001)]);
add("web/no_service_worker_page_notification", { ...granted, serviceWorker: false }, [
  init,
  send(),
  adv(4999),
  adv(1),
]);
add("web/page_notification_click", { ...granted, serviceWorker: false }, [
  init,
  send(),
  { op: "click_notification" },
  adv(6000),
]);
add("web/page_notification_timeout_zero", { ...granted, serviceWorker: false }, [
  config({ timeout: 0 }),
  init,
  send(),
  adv(60_000),
]);
add("web/page_notification_timeout_custom", { ...granted, serviceWorker: false }, [
  config({ timeout: 1234 }),
  init,
  send(),
  adv(1233),
  adv(1),
]);
add("web/page_notification_vibrates", { ...granted, serviceWorker: false }, [init, send()]);
add("web/page_notification_no_vibration_api", { ...granted, serviceWorker: false, vibrate: "absent" }, [init, send()]);
add("web/page_notification_vibration_off", { ...granted, serviceWorker: false }, [
  config({ mobileVibrate: false }),
  init,
  send(),
]);
add("web/page_notification_vibration_throws", { ...granted, serviceWorker: false, vibrate: "throws" }, [
  init,
  send(),
  adv(6000),
]);
add("web/electron_skips_service_worker", { ...granted, userAgent: "Mozilla/5.0 Electron/29.1.0 Chrome/122" }, [
  init,
  send(),
]);
add("web/electron_in_lower_case_is_not_electron", { ...granted, userAgent: "mozilla electron/29.1.0" }, [init, send()]);
add("web/electron_without_version_is_not_electron", { ...granted, userAgent: "Mozilla/5.0 Electron" }, [init, send()]);
add("web/page_notification_cannot_open", { ...granted, serviceWorker: false, openError: "illegal constructor" }, [
  init,
  send(),
  status,
]);
add("web/fallback_after_failed_system_notification", { ...granted, serviceWorker: false, openError: "nope" }, [
  init,
  send("Hi", "There"),
]);
add("web/service_worker_registers_lazily_after_failure", { ...granted, swRegisterError: "early" }, [
  init,
  world({ swRegisterError: null }),
  send(),
  send(),
]);
add("web/send_twice", granted, [init, send("One", "1"), send("Two", "2")]);
add("web/web_off", granted, [config({ webEnabled: false }), init, send(), status]);
add("web/all_off", granted, [config({ enabled: false }), init, send()]);
add("web/sound_only", granted, [config({ webEnabled: false }), init, send()]);
add("web/web_only", granted, [config({ soundEnabled: false }), init, send()]);
add("web/nothing_on", granted, [config({ webEnabled: false, soundEnabled: false }), init, send()]);

add("web/denied_goes_to_the_page", { notification: "denied", texts: TEXTS }, [init, send("Hello", "World"), adv(5001), adv(400)]);
add("web/denied_chinese_hint", { notification: "denied", texts: CHINESE_TEXTS }, [init, send("你好", "世界")]);
add("web/denied_without_texts", { notification: "denied" }, [init, send("Hello", "World")]);
add("web/denied_lead_ends_with_stop", { notification: "denied", texts: TEXTS }, [init, send("Done.", "All fine!")]);
add("web/denied_lead_ends_with_ellipsis", { notification: "denied", texts: TEXTS }, [init, send("Wait", "for it…")]);
add("web/denied_lead_ends_with_cjk_stop", { notification: "denied", texts: TEXTS }, [init, send("好", "完成。")]);
add("web/denied_empty_title", { notification: "denied", texts: TEXTS }, [init, send("", "")]);
add("web/denied_blank_hint", { notification: "denied", texts: { ...TEXTS, "status.notifFallbackPermDenied": "" } }, [
  init,
  send(),
]);
add("web/denied_hint_is_the_key", { notification: "denied", texts: { "status.notifFallbackPermDenied": "status.notifFallbackPermDenied" } }, [
  init,
  send(),
]);
add("web/default_asks_and_is_granted", { ...granted, notification: "default", prompt: "granted" }, [init, send()]);
add("web/default_asks_and_is_denied", { ...granted, notification: "default", prompt: "denied" }, [init, send(), adv(5001)]);
add("web/default_asks_and_is_dismissed", { ...granted, notification: "default", prompt: "default" }, [init, send()]);
add("web/default_prompt_throws", { ...granted, notification: "default", prompt: "throws" }, [init, send()]);
add("web/default_auto_request_off", { ...granted, notification: "default" }, [
  config({ autoRequestPermission: false }),
  init,
  send(),
]);
add("web/default_waits_for_gesture", { ...granted, notification: "default", activation: { active: false, been: true } }, [
  init,
  send(),
  click,
]);
add("web/default_with_active_gesture", { ...granted, notification: "default", activation: { active: true, been: true } }, [
  init,
  send(),
]);
add("web/default_prompt_open_two_sends", { ...granted, notification: "default", prompt: "open" }, [
  init,
  send("A", "a"),
  send("B", "b"),
  { op: "answer_prompt", value: "granted", unordered: true },
]);
add("web/insecure_goes_to_the_page", { ...granted, secure: false }, [init, send(), adv(5001)]);
add("web/unsupported_goes_to_the_page", { notification: null, texts: TEXTS }, [init, send()]);
add("web/unsupported_without_texts", { notification: null }, [init, send()]);
add("web/permission_revoked_after_init", granted, [init, { op: "permission", value: "denied" }, send()]);
add("web/send_result_carries_reason", { notification: "denied", texts: TEXTS }, [init, send(), send()]);
add("web/send_result_without_hint", { notification: "denied" }, [init, send()]);
add("web/send_after_earlier_fallback_has_no_reason", { notification: "denied", texts: TEXTS }, [
  init,
  send(),
  world({ notification: "granted" }),
  { op: "permission", value: "granted" },
  send(),
]);
add("web/send_unnamed_options", granted, [init, send("Hello", "World", {})]);
add("web/send_with_sound_name_option", granted, [init, send("Hello", "World", { sound: "alarm" })]);
add("web/send_with_sound_name_option_empty", granted, [init, send("Hello", "World", { sound: "" })]);
add("web/send_with_sound_name_default", granted, [init, send("Hello", "World", { sound: "default" })]);

// ---- D. sound ---------------------------------------------------------------------------------

add("sound/default_plays", {}, [init, play(), play("default")]);
add("sound/named_missing_falls_to_default", {}, [init, play("alarm")]);
add("sound/custom_name_without_custom_falls_to_default", {}, [init, play("custom")]);
add("sound/custom_preferred", { storage: { [SOUND_KEY]: record() } }, [init, play(), play("default")]);
add("sound/before_init_has_no_context", {}, [play()]);
add("sound/disabled_by_enabled", {}, [init, config({ enabled: false }), play()]);
add("sound/disabled_by_sound_enabled", {}, [init, config({ soundEnabled: false }), play()]);
add("sound/disabled_by_mute", {}, [init, config({ soundMute: true }), play()]);
for (const volume of [0, 0.25, 0.8, 1, 1.5, -2, "Infinity", "-Infinity"]) {
  add(`sound/volume_${volume}`, {}, [init, config({ soundVolume: volume }), play()]);
}
add("sound/volume_nan_fails_every_try", { fetchError: "x" }, [
  init,
  config({ soundVolume: "NaN" }),
  play(),
  adv(500),
  adv(500),
  adv(1),
]);
add("sound/volume_nan_with_default_buffer", {}, [init, config({ soundVolume: "NaN" }), play(), adv(500), adv(500), adv(1)]);
add("sound/suspended_resumes_and_plays", { audio: "suspended" }, [init, play()]);
add("sound/interrupted_resumes_and_plays", { audio: "interrupted" }, [init, play()]);
add("sound/resume_stays_locked", { audio: "suspended", resume: "stays" }, [init, play()]);
add("sound/resume_hangs_waits_300ms", { audio: "suspended", resume: "hangs" }, [init, play(), adv(299), adv(1)]);
add("sound/resume_throws_uses_fallback", { audio: "suspended", resume: "throws", resumeMessage: "not allowed" }, [
  init,
  play(),
]);
add("sound/resume_throws_fallback_synth", { audio: "suspended", resume: "throws", fetchError: "x" }, [init, play()]);
add("sound/never_used_page_skips_resume", { audio: "suspended", activation: { active: false, been: false } }, [
  init,
  play(),
  adv(400),
]);
add("sound/used_page_before_resumes", { audio: "suspended", activation: { active: false, been: true } }, [init, play()]);
add("sound/locked_then_unlocked_by_click", { audio: "suspended", resume: "stays" }, [
  init,
  play(),
  world({ resume: "runs" }),
  click,
  play(),
]);
add("sound/unlock_events", { audio: "suspended", resume: "stays" }, [
  init,
  fire("keydown"),
  fire("touchstart"),
  fire("touchend"),
  fire("click"),
  world({ resume: "runs" }),
  fire("touchend"),
  fire("click"),
]);
add("sound/unlock_resume_throws_keeps_listeners", { audio: "suspended", resume: "throws" }, [
  init,
  click,
  world({ resume: "runs" }),
  click,
  click,
]);
add("sound/unlock_resume_hangs_keeps_listeners", { audio: "suspended", resume: "hangs" }, [init, click, adv(1000), click]);
add("sound/state_back_to_interrupted_rebinds", { audio: "running" }, [
  init,
  { op: "audio_state", value: "interrupted" },
  { op: "audio_state", value: "interrupted" },
  click,
  { op: "audio_state", value: "running" },
  click,
]);
add("sound/state_runs_without_an_event_the_gesture_takes_the_listeners_off", { audio: "suspended", resume: "stays" }, [
  init,
  { op: "audio_state", value: "running", silent: true },
  click,
  click,
]);
add("sound/state_stops_without_an_event_nothing_binds", { audio: "running" }, [
  init,
  { op: "audio_state", value: "suspended", silent: true },
  click,
  { op: "audio_state", value: "suspended" },
  click,
]);
add("sound/state_to_suspended_then_running", { audio: "suspended", resume: "stays" }, [
  init,
  { op: "audio_state", value: "running" },
  { op: "audio_state", value: "suspended" },
  { op: "audio_state", value: "suspended" },
  { op: "audio_state", value: "closed" },
  click,
]);
add("sound/start_throws_retries_then_fallback", { startError: "bad buffer" }, [init, play(), adv(499), adv(1), adv(500), adv(1)]);
add("sound/start_throws_fallback_synth", { startError: "bad buffer", fetchError: "x" }, [init, play(), adv(1100)]);
add("sound/start_recovers_on_retry", { startError: "bad buffer" }, [init, play(), adv(200), world({ startError: null }), adv(400)]);
add("sound/no_context_uses_element", { audio: null }, [init, play(), play("alarm")]);
add("sound/no_context_element_volume", { audio: null }, [init, config({ soundVolume: 0.3 }), play()]);
add("sound/no_context_element_rejects", { audio: null, element: "rejects" }, [init, play()]);
add("sound/no_context_element_throws", { audio: null, element: "throws", elementMessage: "no audio" }, [init, play()]);
add("sound/no_context_element_throws_no_vibration", { audio: null, element: "throws", vibrate: "absent" }, [init, play()]);
add("sound/no_context_element_throws_vibration_off", { audio: null, element: "throws" }, [
  config({ mobileVibrate: false }),
  init,
  play(),
]);
add("sound/no_context_element_throws_vibration_fails", { audio: null, element: "throws", vibrate: "throws" }, [init, play()]);
add("sound/no_context_rejected_element_vibration_off", { audio: null, element: "rejects" }, [
  config({ mobileVibrate: false }),
  init,
  play(),
]);
add("sound/no_context_volume_nan", { audio: null }, [init, config({ soundVolume: "NaN" }), play()]);
add("sound/synth_buffer_when_default_missing", { fetchError: "x" }, [init, play(), play("custom"), play("alarm")]);
add("sound/synth_not_used_on_locked_context", { fetchError: "x", audio: "suspended", resume: "stays" }, [init, play()]);
add("sound/no_buffers_at_all_uses_element", { fetchError: "x", bufferError: "y" }, [init, play(), play("alarm")]);
add("sound/no_buffers_context_suspended", { fetchError: "x", bufferError: "y", audio: "suspended" }, [init, play()]);
add("sound/synth_start_throws_then_element", { fetchError: "x", startError: "no start" }, [init, play()]);
add("sound/send_plays_sound_channel", { notification: "granted" }, [init, send()]);
add("sound/custom_after_save", {}, [init, save(file("bell.wav", "audio/wav", 1000, wav())), play()]);
add("sound/custom_cleared_falls_back", { storage: { [SOUND_KEY]: record() } }, [
  init,
  { op: "clear_sound" },
  play(),
]);

// ---- E. the custom sound ----------------------------------------------------------------------

add("custom/save_ok", {}, [init, save(file("bell.wav", "audio/wav", 1000, wav())), meta, status]);
add("custom/save_without_init", {}, [save(file("bell.wav", "audio/wav", 1000, wav())), meta]);
add("custom/mime_in_capitals", {}, [init, save(file("bell.wav", "AUDIO/WAV", 1000, wav()))]);
add("custom/mime_unknown_extension_allowed", {}, [init, save(file("tone.M4A", "video/mp4", 1000, wav()))]);
add("custom/mime_empty_extension_allowed", {}, [init, save(file("tone.flac", "", 1000, wav()))]);
add("custom/mime_other_refused", {}, [init, save(file("notes.txt", "text/plain", 10, wav())), meta]);
add("custom/mime_extension_only_a_dot", {}, [init, save(file(".mp3", "text/plain", 10, wav()))]);
add("custom/mime_name_without_extension", {}, [init, save(file("mp3", "text/plain", 10, wav()))]);
add("custom/mime_empty_everything", {}, [init, save(file("", "", 10, wav()))]);
for (const [label, mime] of [
  ["mpeg", "audio/mpeg"],
  ["wave", "audio/wave"],
  ["x_wav", "audio/x-wav"],
  ["ogg", "audio/ogg"],
  ["webm", "audio/webm"],
  ["aac", "audio/aac"],
  ["mp4", "audio/mp4"],
  ["flac", "audio/flac"],
  ["x_m4a", "audio/x-m4a"],
  ["m4a", "audio/m4a"],
  ["x_flac", "audio/x-flac"],
  ["vnd_wave", "audio/vnd.wave"],
  ["video", "video/mp4"],
  ["aiff", "audio/aiff"],
]) {
  add(`custom/mime_${label}`, {}, [init, save(file("sound.bin", mime, 10, wav()))]);
}
for (const extension of ["mp3", "wav", "ogg", "oga", "opus", "m4a", "flac", "webm", "aac", "mid", "txt"]) {
  add(`custom/extension_${extension}`, {}, [init, save(file(`sound.${extension}`, "application/octet-stream", 10, wav()))]);
}
add("custom/size_at_the_limit", {}, [init, save(file("a.wav", "audio/wav", 700 * 1024, wav()))]);
add("custom/size_over_the_limit", {}, [init, save(file("a.wav", "audio/wav", 700 * 1024 + 1, wav())), meta]);
add("custom/size_huge", {}, [init, save(file("a.wav", "audio/wav", 3_221_225_472, wav()))]);
add("custom/size_zero", {}, [init, save(file("a.wav", "audio/wav", 0, wav())), meta]);
add("custom/size_fraction", {}, [init, save(file("a.wav", "audio/wav", 10.5, wav())), meta]);
add("custom/read_fails", {}, [init, save(file("a.wav", "audio/wav", 10, undefined, "cannot read")), meta]);
add("custom/read_gives_no_data_uri", {}, [init, save(file("a.wav", "audio/wav", 10, "plain text"))]);
add("custom/read_gives_nothing", {}, [init, save(file("a.wav", "audio/wav", 10, ""))]);
add("custom/read_gives_data_in_capitals", {}, [init, save(file("a.wav", "audio/wav", 10, "DATA:audio/wav;base64,AAAA"))]);
add("custom/preflight_decode_fails", { decode: [{ seconds: 0.5 }, { fails: "Unable to decode audio data" }] }, [
  init,
  save(file("a.wav", "audio/wav", 10, wav())),
  meta,
]);
add("custom/duration_at_the_limit", { decode: [{ seconds: 0.5 }, { seconds: 30 }] }, [
  init,
  save(file("a.wav", "audio/wav", 10, wav())),
]);
add("custom/duration_over_the_limit", { decode: [{ seconds: 0.5 }, { seconds: 30.5 }] }, [
  init,
  save(file("a.wav", "audio/wav", 10, wav())),
  meta,
]);
add("custom/duration_huge", { decode: [{ seconds: 0.5 }, { seconds: 7200 }] }, [init, save(file("a.wav", "audio/wav", 10, wav()))]);
add("custom/storage_full", { storageFull: true }, [init, save(file("a.wav", "audio/wav", 10, wav())), meta]);
add("custom/storage_blocked", { storageBlocked: true }, [init, save(file("a.wav", "audio/wav", 10, wav()))]);
add("custom/storage_limit_small", { storageLimit: 100 }, [init, save(file("a.wav", "audio/wav", 10, wav()))]);
add("custom/second_decode_fails_after_store", { decode: [{ seconds: 0.5 }, { seconds: 1 }, { fails: "second try" }] }, [
  init,
  save(file("a.wav", "audio/wav", 10, wav())),
  meta,
  play(),
]);
add("custom/no_audio_api_stores_then_clears", { audio: null }, [init, save(file("a.wav", "audio/wav", 10, wav())), meta]);
add("custom/audio_context_throws_stores_then_clears", { audioCreateError: "no" }, [
  init,
  save(file("a.wav", "audio/wav", 10, wav())),
]);
add("custom/not_a_base64_data_uri", {}, [init, save(file("a.wav", "audio/wav", 10, "data:audio/wav,AAAA"))]);
add("custom/base64_with_parameters", {}, [init, save(file("a.wav", "audio/wav", 10, "data:audio/wav;codecs=x;base64,AAAA"))]);
add("custom/base64_marker_in_capitals", {}, [init, save(file("a.wav", "audio/wav", 10, "data:audio/wav;BASE64,AAAA"))]);
add("custom/base64_marker_without_media_type", {}, [init, save(file("a.wav", "audio/wav", 10, "data:;base64,AAAA"))]);
add("custom/base64_marker_mid_text", {}, [init, save(file("a.wav", "audio/wav", 10, "data:audio/wav;base64x,AAAA"))]);
add("custom/base64_without_comma", {}, [init, save(file("a.wav", "audio/wav", 10, "data:audio/wav;base64"))]);
add("custom/base64_broken", {}, [init, save(file("a.wav", "audio/wav", 10, "data:audio/wav;base64,@@@"))]);
add("custom/base64_without_padding", {}, [init, save(file("a.wav", "audio/wav", 10, "data:audio/wav;base64,AAAAAA"))]);
add("custom/base64_with_spaces", {}, [init, save(file("a.wav", "audio/wav", 10, "data:audio/wav;base64,AA AA\nAAAA"))]);
add("custom/base64_empty_payload", {}, [init, save(file("a.wav", "audio/wav", 10, "data:audio/wav;base64,"))]);
add("custom/base64_url_alphabet", {}, [init, save(file("a.wav", "audio/wav", 10, "data:audio/wav;base64,AA-_"))]);
add("custom/base64_bad_length", {}, [init, save(file("a.wav", "audio/wav", 10, "data:audio/wav;base64,A"))]);
add("custom/base64_extra_padding", {}, [init, save(file("a.wav", "audio/wav", 10, "data:audio/wav;base64,AA==="))]);
add("custom/name_empty_is_custom", {}, [init, save(file("", "audio/wav", 10, wav())), meta]);
add("custom/name_unicode", {}, [init, save(file("铃声🔔.wav", "audio/wav", 10, wav())), meta]);
add("custom/save_twice", {}, [
  init,
  save(file("one.wav", "audio/wav", 10, wav())),
  save(file("two.mp3", "audio/mpeg", 20, wav(5))),
  meta,
]);
add("custom/save_after_clear", {}, [
  init,
  save(file("one.wav", "audio/wav", 10, wav())),
  { op: "clear_sound" },
  meta,
  play(),
]);
add("custom/clear_nothing", {}, [init, { op: "clear_sound" }, meta]);
add("custom/clear_with_blocked_storage", { storageBlocked: true }, [init, { op: "clear_sound" }]);
add("custom/meta_missing_fields", { storage: { [SOUND_KEY]: JSON.stringify({}) } }, [meta]);
add("custom/meta_number_text", { storage: { [SOUND_KEY]: JSON.stringify({ name: "n", mime: "m", size: "12.5" }) } }, [meta]);
add("custom/meta_size_garbage", { storage: { [SOUND_KEY]: JSON.stringify({ name: "n", size: "big" }) } }, [meta]);
add("custom/meta_name_a_number", { storage: { [SOUND_KEY]: JSON.stringify({ name: 7, mime: null, size: null }) } }, [meta]);
add("custom/meta_empty_name", { storage: { [SOUND_KEY]: JSON.stringify({ name: "", mime: "audio/x", size: 3 }) } }, [meta]);
add("custom/meta_not_an_object", { storage: { [SOUND_KEY]: JSON.stringify("text") } }, [meta]);
add("custom/meta_array", { storage: { [SOUND_KEY]: JSON.stringify([1]) } }, [meta]);
add("custom/meta_not_json", { storage: { [SOUND_KEY]: "{" } }, [meta]);
add("custom/meta_blocked_storage", { storageBlocked: true }, [meta]);
add("custom/meta_empty_text", { storage: { [SOUND_KEY]: "" } }, [meta]);
add("custom/meta_negative_size", { storage: { [SOUND_KEY]: JSON.stringify({ name: "n", size: -4 }) } }, [meta]);

// ---- F. new tasks -----------------------------------------------------------------------------

const hintTexts = { notification: "granted", texts: TEXTS };

add("new_tasks/visible_with_hint", hintTexts, [init, newTasks(1, ["t1"], "Do the thing")]);
add("new_tasks/visible_without_hint_shows_card", { ...hintTexts, hint: false }, [
  init,
  newTasks(1, ["t1"], "Do the thing"),
  adv(2998),
  adv(1),
  adv(1),
  adv(299),
  adv(1),
]);
add("new_tasks/visible_card_closed_early", { ...hintTexts, hint: false }, [
  init,
  newTasks(2, ["a", "b"]),
  adv(500),
  { op: "click_close" },
  adv(400),
]);
add("new_tasks/visible_card_closed_twice", { ...hintTexts, hint: false }, [
  init,
  newTasks(2, ["a", "b"]),
  { op: "click_close" },
  { op: "click_close" },
  adv(400),
]);
add("new_tasks/away_hidden", { ...hintTexts, away: "hidden" }, [init, newTasks(1, ["t1"], "Do the thing")]);
add("new_tasks/away_blurred", { ...hintTexts, away: "blurred" }, [init, newTasks(1, ["t1"])]);
add("new_tasks/away_denied", { notification: "denied", texts: TEXTS, away: "hidden" }, [
  init,
  newTasks(3, ["a", "b", "c"]),
  adv(7000),
]);
add("new_tasks/away_default_asks", { notification: "default", prompt: "granted", texts: TEXTS, away: "hidden" }, [
  init,
  newTasks(1, ["a"]),
]);
add("new_tasks/away_unsupported", { notification: null, texts: TEXTS, away: "hidden" }, [init, newTasks(1, ["a"])]);
add("new_tasks/away_web_off", { ...hintTexts, away: "hidden" }, [config({ webEnabled: false }), init, newTasks(1, ["a"])]);
add("new_tasks/away_title_flash_runs", { notification: "denied", texts: TEXTS, away: "hidden" }, [
  init,
  newTasks(1, ["a"]),
  adv(3000),
  adv(3000),
  adv(1000),
]);
add("new_tasks/count_zero", hintTexts, [init, newTasks(0, ["a"])]);
add("new_tasks/count_negative", hintTexts, [init, newTasks(-3, ["a"])]);
add("new_tasks/count_fraction_floors", hintTexts, [init, newTasks(2.9, [])]);
add("new_tasks/count_fraction_below_one", hintTexts, [init, newTasks(0.9, ["a"])]);
add("new_tasks/count_null_uses_ids", hintTexts, [init, newTasks(null, ["a", "b"])]);
add("new_tasks/count_nan_uses_ids", hintTexts, [init, newTasks("NaN", ["a"])]);
add("new_tasks/count_infinity_uses_ids", hintTexts, [init, newTasks("Infinity", ["a", "b", "c"])]);
add("new_tasks/count_null_no_ids", hintTexts, [init, newTasks(null, [])]);
add("new_tasks/count_only", hintTexts, [init, newTasks(5)]);
add("new_tasks/count_one_without_ids", hintTexts, [init, newTasks(1)]);
add("new_tasks/count_one_with_two_ids", hintTexts, [init, newTasks(1, ["a", "b"])]);
add("new_tasks/count_two_with_one_id", hintTexts, [init, newTasks(2, ["a"])]);
add("new_tasks/empty_ids_are_skipped", hintTexts, [init, newTasks(null, ["", "a", ""]), newTasks(1, ["", "a"])]);
add("new_tasks/ids_all_empty", hintTexts, [init, newTasks(null, ["", ""])]);
add("new_tasks/large_count", hintTexts, [init, newTasks(1e15, [])]);
add("new_tasks/disabled", hintTexts, [config({ enabled: false }), init, newTasks(1, ["a"])]);
add("new_tasks/sound_off", hintTexts, [config({ soundEnabled: false }), init, newTasks(1, ["a"])]);
add("new_tasks/muted", hintTexts, [config({ soundMute: true }), init, newTasks(1, ["a"])]);
add("new_tasks/sound_locked_before_first_click", { ...hintTexts, audio: "suspended", activation: { active: false, been: false } }, [
  init,
  newTasks(1, ["a"]),
  click,
  newTasks(1, ["a"]),
]);
add("new_tasks/summary_trimmed", hintTexts, [init, newTasks(1, ["a"], "  line one\n\n  line   two\t")]);
add("new_tasks/summary_blank_uses_id", hintTexts, [init, newTasks(1, ["a"], " \n\t ")]);
add("new_tasks/summary_long_gets_ellipsis", hintTexts, [init, newTasks(1, ["a"], "x".repeat(150))]);
add("new_tasks/summary_exactly_100", hintTexts, [init, newTasks(1, ["a"], "y".repeat(100))]);
add("new_tasks/summary_99", hintTexts, [init, newTasks(1, ["a"], "y".repeat(99))]);
add("new_tasks/summary_100_with_padding", hintTexts, [init, newTasks(1, ["a"], `  ${"z".repeat(98)}  `)]);
add("new_tasks/summary_emoji_cut", hintTexts, [init, newTasks(1, ["a"], "😀".repeat(120))]);
add("new_tasks/summary_ignored_for_many", hintTexts, [init, newTasks(2, ["a", "b"], "ignored")]);
add("new_tasks/texts_missing", { notification: "granted" }, [init, newTasks(1, ["a"]), newTasks(3, [])]);
add("new_tasks/texts_empty_use_english", { notification: "granted", texts: { "notify.newTask": "", "page.noContent.newTasks": "" } }, [
  init,
  newTasks(1, ["a"]),
  newTasks(1, []),
  newTasks(4, []),
]);
add("new_tasks/texts_with_extra_places", { notification: "granted", texts: { "notify.newTask": "{id}/{id}/{other}" } }, [
  init,
  newTasks(1, ["a"]),
]);
add("new_tasks/id_with_braces", { notification: "granted", texts: TEXTS }, [init, newTasks(1, ["{count}"])]);
add("new_tasks/no_service_worker", { ...hintTexts, away: "hidden", serviceWorker: false }, [init, newTasks(1, ["a"]), adv(5001)]);
add("new_tasks/twice", hintTexts, [init, newTasks(1, ["a"]), newTasks(1, ["b"])]);

// ---- G. dispatch ------------------------------------------------------------------------------

add("dispatch/new_tasks", hintTexts, [init, { op: "dispatch_new_tasks", count: 2, ids: ["a", "b"] }]);
add("dispatch/new_tasks_hint_missing", { ...hintTexts, hint: false }, [
  init,
  { op: "dispatch_new_tasks", count: 1, ids: ["a"], summary: "Look" },
  adv(3400),
]);
add("dispatch/new_tasks_ignored", hintTexts, [init, { op: "dispatch_new_tasks", count: 0, ids: [] }]);
add("dispatch/message", hintTexts, [init, { op: "dispatch_message", title: "Hello", message: "There", unordered: true }]);
add("dispatch/message_empty_strings", hintTexts, [init, { op: "dispatch_message", title: "", message: "", unordered: true }]);
add("dispatch/message_denied", { notification: "denied", texts: TEXTS }, [
  init,
  { op: "dispatch_message", title: "Hello", message: "There", unordered: true },
  adv(6000),
]);

// ---- H. the test button -----------------------------------------------------------------------

add("test/granted", { notification: "granted", texts: TEXTS }, [init, test]);
add("test/granted_no_service_worker", { notification: "granted", texts: TEXTS, serviceWorker: false }, [init, test, adv(5001)]);
add("test/denied", { notification: "denied", texts: TEXTS }, [init, test, adv(7000)]);
add("test/denied_without_texts", { notification: "denied" }, [init, test, adv(7000)]);
add("test/default_prompt_granted", { notification: "default", prompt: "granted", texts: TEXTS }, [init, test]);
add("test/default_prompt_denied", { notification: "default", prompt: "denied", texts: TEXTS }, [init, test, adv(7000)]);
add("test/default_dismissed", { notification: "default", prompt: "default", texts: TEXTS }, [init, test, adv(7000)]);
add("test/default_auto_off", { notification: "default", texts: TEXTS }, [config({ autoRequestPermission: false }), init, test, adv(7000)]);
add("test/insecure", { secure: false, texts: TEXTS }, [init, test, adv(7000)]);
add("test/unsupported", { notification: null, texts: TEXTS }, [init, test, adv(7000)]);
add("test/web_off_sound_plays", { notification: "granted", texts: TEXTS }, [config({ webEnabled: false }), init, test]);
add("test/web_off_sound_off", { notification: "granted", texts: TEXTS }, [
  config({ webEnabled: false, soundEnabled: false }),
  init,
  test,
]);
add("test/web_off_sound_locked", { notification: "granted", texts: TEXTS, audio: "suspended", resume: "stays" }, [
  config({ webEnabled: false }),
  init,
  test,
]);
add("test/all_off", { notification: "granted", texts: TEXTS }, [config({ enabled: false }), init, test]);
add("test/muted", { notification: "granted", texts: TEXTS }, [config({ soundMute: true }), init, test]);
add("test/shown_but_sound_fails", { notification: "granted", texts: TEXTS, audio: null, element: "throws" }, [init, test]);
add("test/without_texts", { notification: "granted" }, [init, test]);
add("test/system_notification_fails", { notification: "granted", texts: TEXTS, serviceWorker: false, openError: "no" }, [init, test]);

// ---- I. the card in the page ------------------------------------------------------------------

const denied = { notification: "denied", texts: TEXTS };

add("card/auto_closes_after_timeout", denied, [init, send(), adv(4999), adv(1), adv(299), adv(1)]);
add("card/closed_by_click", denied, [init, send(), adv(100), { op: "click_close" }, adv(299), adv(1)]);
add("card/closed_twice", denied, [init, send(), { op: "click_close" }, { op: "click_close" }, adv(400)]);
add("card/click_after_removal", denied, [init, send(), adv(5400), { op: "click_close" }]);
add("card/click_without_card", denied, [{ op: "click_close" }]);
add("card/timeout_zero_stays", denied, [config({ timeout: 0 }), init, send(), adv(60_000)]);
add("card/timeout_negative_stays", denied, [config({ timeout: -5 }), init, send(), adv(10_000)]);
add("card/timeout_fraction_floors", denied, [config({ timeout: 2.7 }), init, send(), adv(2), adv(300)]);
add("card/timeout_nan_is_five_seconds", denied, [config({ timeout: "NaN" }), init, send(), adv(4999), adv(1), adv(300)]);
add("card/timeout_infinity_is_five_seconds", denied, [config({ timeout: "Infinity" }), init, send(), adv(5000), adv(300)]);
add("card/timeout_one", denied, [config({ timeout: 1 }), init, send(), adv(2), adv(300)]);
add("card/timeout_shorter_than_slide_in", denied, [config({ timeout: 5 }), init, send(), adv(11), adv(300)]);
add("card/timeout_ten", denied, [config({ timeout: 10 }), init, send(), adv(11), adv(300)]);
add("card/two_cards", denied, [init, send("A", "a"), adv(10), send("B", "b"), { op: "click_close" }, adv(6000)]);
add("card/unsupported_has_card", { notification: null }, [init, send(), adv(5400)]);
add("card/insecure_has_card", { secure: false }, [init, send(), adv(5400)]);
add("card/default_permission_has_no_card", { notification: "default", prompt: "default" }, [init, send(), adv(5400)]);
add("card/granted_permission_system_fails_has_no_card", { notification: "granted", serviceWorker: false, openError: "x" }, [
  init,
  send(),
  adv(5400),
]);
add("card/text_with_markup", denied, [init, send("<b>x</b>", "a & b <script>")]);
add("card/title_and_message_long", denied, [init, send("T".repeat(300), "m".repeat(2000))]);

// ---- J. the log of fallback events ------------------------------------------------------------

// One flow, so that the log keeps the events in the order that they happened: a new request while
// the tab is away and the permission is denied. `send` starts two flows, and the replay then reads
// the log as a set.
const away = { notification: "denied", texts: TEXTS, away: "hidden" };
const arrival = newTasks(1, ["t"], "Summary");

add("log/event_shape", away, [init, arrival, adv(1)]);
add("log/event_shape_from_send", denied, [init, send("Hello", "World"), adv(1)]);
add("log/event_has_user_agent_and_url", { ...away, userAgent: "UA/1.0 (x)", href: "https://host.test:8080/path?q=1#h" }, [init, arrival]);
add("log/appends_to_older_events", { ...away, storage: { [LOG_KEY]: events(3) } }, [init, arrival]);
add("log/drops_events_older_than_a_week", { ...away, storage: { [LOG_KEY]: events(3, { age: 8 * DAY }) } }, [init, arrival]);
add("log/keeps_events_just_inside_a_week", { ...away, storage: { [LOG_KEY]: events(2, { age: 7 * DAY - 10_000 }) } }, [init, arrival]);
add("log/drops_events_exactly_a_week_old", {
  ...away,
  storage: {
    [LOG_KEY]: JSON.stringify([
      { type: "x", data: {}, timestamp: START - 7 * DAY },
      { type: "y", data: {}, timestamp: START - 7 * DAY + 1 },
    ]),
  },
}, [init, arrival]);
add("log/keeps_the_last_49", { ...away, storage: { [LOG_KEY]: events(60) } }, [init, arrival]);
add("log/keeps_49_of_49", { ...away, storage: { [LOG_KEY]: events(49) } }, [init, arrival]);
add("log/keeps_48_of_48", { ...away, storage: { [LOG_KEY]: events(48) } }, [init, arrival]);
add("log/old_events_do_not_count_toward_the_cap", {
  ...away,
  storage: { [LOG_KEY]: JSON.stringify([...JSON.parse(events(30, { age: 8 * DAY })), ...JSON.parse(events(49))]) },
}, [init, arrival]);
add("log/size_warning", { ...away, storage: { [LOG_KEY]: events(49, { size: 2200 }) } }, [init, arrival]);
add("log/size_just_under_the_warning", { ...away, storage: { [LOG_KEY]: events(10, { size: 9800 }) } }, [init, arrival]);
add("log/size_counts_bytes_not_characters", { ...away, storage: { [LOG_KEY]: events(10, { size: 0 }) } }, [
  init,
  { op: "dispatch_message", title: "你".repeat(40_000), message: "好".repeat(10_000), unordered: true },
]);
add("log/unreadable_payload", { ...away, storage: { [LOG_KEY]: "not json" } }, [init, arrival]);
add("log/payload_is_an_object", { ...away, storage: { [LOG_KEY]: "{}" } }, [init, arrival]);
add("log/payload_is_null", { ...away, storage: { [LOG_KEY]: "null" } }, [init, arrival]);
add("log/payload_is_a_number", { ...away, storage: { [LOG_KEY]: "5" } }, [init, arrival]);
add("log/payload_is_a_string", { ...away, storage: { [LOG_KEY]: '"text"' } }, [init, arrival]);
add("log/payload_has_a_null_item", { ...away, storage: { [LOG_KEY]: "[null]" } }, [init, arrival]);
add("log/payload_has_a_number_item", { ...away, storage: { [LOG_KEY]: "[5]" } }, [init, arrival]);
add("log/payload_has_item_without_timestamp", { ...away, storage: { [LOG_KEY]: '[{"type":"x"}]' } }, [init, arrival]);
add("log/payload_timestamp_is_text", { ...away, storage: { [LOG_KEY]: JSON.stringify([{ timestamp: "9999999999999" }]) } }, [init, arrival]);
add("log/payload_empty_text", { ...away, storage: { [LOG_KEY]: "" } }, [init, arrival]);
add("log/payload_empty_array", { ...away, storage: { [LOG_KEY]: "[]" } }, [init, arrival]);
add("log/storage_full", { ...away, storageFull: true }, [init, arrival]);
add("log/storage_blocked", { ...away, storageBlocked: true }, [init, arrival]);
add("log/storage_full_with_old_events", { ...away, storageFull: true, storage: { [LOG_KEY]: events(5) } }, [init, arrival]);
add("log/quota_hit_prunes_to_20", { ...away, storageLimit: 30_000, storage: { [LOG_KEY]: events(40, { size: 700 }) } }, [init, arrival]);
add("log/quota_hit_prunes_to_a_day", {
  ...away,
  storageLimit: 30_000,
  storage: { [LOG_KEY]: JSON.stringify([...JSON.parse(events(20, { age: 3 * DAY, size: 700 })), ...JSON.parse(events(10, { size: 700 }))]) },
}, [init, arrival]);
add("log/quota_hit_nothing_left", { ...away, storageLimit: 400, storage: { [LOG_KEY]: events(3, { size: 100 }) } }, [init, arrival]);
add("log/quota_hit_prune_not_json", { ...away, storageLimit: 10 }, [init, arrival]);
add("log/audio_events_recorded", { audio: "suspended", resume: "stays" }, [init, play()]);
add("log/audio_no_context", { audio: null }, [init, play("alarm")]);
add("log/audio_resume_failed", { audio: "suspended", resume: "throws", resumeMessage: "locked down" }, [init, play()]);
add("log/audio_buffer_not_found", { fetchError: "x", bufferError: "y", audio: "running" }, [init, play()]);
add("log/audio_playback_failed", { startError: "bad", audio: "running" }, [init, play(), adv(1100)]);
add("log/audio_many_events_cap", { audio: null, storage: { [LOG_KEY]: events(49) } }, [init, play(), play(), play()]);
add("log/events_from_several_sources", { notification: "denied", texts: TEXTS, audio: null, away: "hidden" }, [init, arrival, play(), arrival]);
add("log/events_from_both_flows_of_send", { notification: "denied", texts: TEXTS, audio: null }, [init, send(), play(), send()]);

// ---- K. the title -----------------------------------------------------------------------------

add("title/flash_runs_six_times", denied, [init, send(), adv(1000), adv(1000), adv(1000), adv(1000), adv(1000), adv(1000), adv(1000)]);
add("title/flash_without_translation", { notification: "denied" }, [init, send("Hi", "x"), adv(6000)]);
add("title/flash_restarts_on_second_fallback", denied, [init, send("One", "1"), adv(2500), send("Two", "2"), adv(6000)]);
add("title/flash_restart_before_first_tick", denied, [init, send("One", "1"), adv(500), send("Two", "2"), adv(6000)]);
add("title/page_changes_title_during_flash", denied, [init, send("One", "1"), adv(1500), title("Changed"), adv(1000), adv(1000), adv(3000)]);
add("title/page_changes_title_before_flash_ends", denied, [init, send("One", "1"), adv(5500), title("Late"), adv(2000)]);
add("title/original_empty", { ...denied, title: "" }, [init, send("One", "1"), adv(7000)]);
add("title/flash_message_is_the_title_only", denied, [init, send("Only", "Ignored"), adv(1000)]);
add("title/flash_with_place_in_title", denied, [init, send("{message}", "x"), adv(1000)]);
add("title/no_flash_for_system_notification", { notification: "granted" }, [init, send(), adv(7000)]);
add("title/flash_for_visible_tab_too", { ...denied, away: "no" }, [init, send(), adv(2000)]);

// ---- L. one flow of each kind, to catch interplay -----------------------------------------------

add("flow/first_visit", { notification: "default", prompt: "granted", texts: TEXTS, audio: "suspended", activation: { active: false, been: false } }, [
  init,
  newTasks(1, ["a"], "First"),
  click,
  newTasks(1, ["b"], "Second"),
  send("Hello", "World"),
  status,
]);
add("flow/denied_user_never_asked_again", { notification: "default", prompt: "denied", texts: TEXTS }, [
  init,
  click,
  adv(1),
  send("Hello", "World"),
  click,
  send("Hello", "Again"),
  adv(6000),
]);
add("flow/settings_dialog", { notification: "default", prompt: "granted", texts: TEXTS }, [
  init,
  config({ soundVolume: 0.4, soundMute: false, autoRequestPermission: true }),
  { op: "request_permission" },
  test,
  save(file("ding.mp3", "audio/mpeg", 4000, wav())),
  play("custom"),
  { op: "clear_sound" },
  meta,
  status,
]);
add("flow/offline_page", { notification: "granted", serviceWorker: false, audio: null, texts: TEXTS }, [
  init,
  newTasks(1, ["a"], "Offline"),
  send(),
  adv(6000),
]);

// ---- M. seeded random scenarios -----------------------------------------------------------------

const randomSpec = (r) => {
  const spec = {};
  spec.notification = r.chance(0.08) ? null : r.pick(["default", "default", "granted", "granted", "denied"]);
  if (r.chance(0.15)) spec.secure = r.pick([false, null]);
  if (r.chance(0.3)) spec.activation = r.pick([{ active: true, been: true }, { active: false, been: true }, { active: false, been: false }]);
  if (r.chance(0.3)) spec.away = r.pick(["hidden", "blurred"]);
  if (r.chance(0.08)) spec.userAgent = "Mozilla/5.0 Electron/29.0.0";
  spec.prompt = r.pick(["granted", "granted", "denied", "default", "throws", "open"]);
  if (r.chance(0.15)) spec.serviceWorker = false;
  if (r.chance(0.1)) spec.swRegisterError = "register failed";
  if (r.chance(0.2)) spec.swListing = r.pick(["dropped", "throws", "missing"]);
  if (r.chance(0.08)) spec.swShowError = "show failed";
  if (r.chance(0.08)) spec.openError = "cannot open";
  if (r.chance(0.2)) spec.vibrate = r.pick(["absent", "throws"]);
  if (r.chance(0.35)) spec.audio = r.pick([null, "suspended", "suspended", "interrupted", "closed"]);
  if (r.chance(0.08)) spec.audioCreateError = "no context";
  if (r.chance(0.2)) spec.resume = r.pick(["stays", "throws", "hangs"]);
  if (r.chance(0.15)) spec.fetchError = "offline";
  if (r.chance(0.1)) spec.bufferError = "no buffer";
  if (r.chance(0.12)) spec.startError = "no start";
  if (r.chance(0.1)) spec.decode = [{ seconds: 0.5 }, r.pick([{ fails: "bad" }, { seconds: 31 }, { seconds: 2 }])];
  if (r.chance(0.15)) spec.element = r.pick(["throws", "rejects"]);
  if (r.chance(0.1)) spec.hint = false;
  if (r.chance(0.08)) spec.storageBlocked = true;
  else if (r.chance(0.08)) spec.storageFull = true;
  if (r.chance(0.15)) spec.storage = { [SOUND_KEY]: record(), [LOG_KEY]: events(r.int(0, 60)) };
  spec.texts = r.pick([TEXTS, TEXTS, CHINESE_TEXTS, {}]);
  return spec;
};

const SOUND_FILES = [
  file("bell.wav", "audio/wav", 1000, wav()),
  file("bell.mp3", "audio/mpeg", 800, wav(6)),
  file("notes.txt", "text/plain", 10, wav()),
  file("big.wav", "audio/wav", 800 * 1024, wav()),
  file("broken.wav", "audio/wav", 10, "data:audio/wav;base64,@@"),
  file("unreadable.wav", "audio/wav", 10, undefined, "read error"),
  file("odd.m4a", "video/mp4", 10, wav()),
];

const randomStep = (r) => {
  const pick = r.int(0, 99);
  if (pick < 12) return adv(r.pick([1, 5, 50, 299, 300, 500, 1000, 3000, 5000, 6001]));
  if (pick < 22) return r.pick([click, fire("keydown"), fire("touchstart"), fire("touchend")]);
  if (pick < 27) return init;
  if (pick < 36) {
    const values = {};
    for (const [key, options] of [
      ["enabled", [true, false]],
      ["webEnabled", [true, false]],
      ["soundEnabled", [true, false]],
      ["soundMute", [true, false]],
      ["autoRequestPermission", [true, false]],
      ["mobileVibrate", [true, false]],
      ["timeout", [0, 1, 1234, 5000, -1, "NaN", "Infinity"]],
      ["soundVolume", [0, 0.3, 1, 2, -1, "NaN", "Infinity"]],
      ["icon", ["/a.png", ""]],
    ]) {
      if (r.chance(0.2)) values[key] = r.pick(options);
    }
    return config(values);
  }
  if (pick < 42) return { op: "permission", value: r.pick(["default", "granted", "denied"]) };
  if (pick < 46) return { op: "audio_state", value: r.pick(["running", "suspended", "interrupted"]) };
  if (pick < 56) return send(r.pick(["Hi", "", "A title"]), r.pick(["Body", "", "x. "]), r.pick([undefined, {}, { tag: "t" }, { requireInteraction: true }]));
  if (pick < 61) return play(r.pick([undefined, undefined, "default", "custom", "alarm"]));
  if (pick < 69) {
    const ids = Array.from({ length: r.int(0, 3) }, (_, index) => r.pick(["", `id${index}`]));
    return newTasks(r.pick([null, 0, 1, 1, 2, 3.7, -1, "NaN"]), ids, r.pick([undefined, "", "Summary text", "x".repeat(130)]));
  }
  if (pick < 72) return { op: "dispatch_new_tasks", count: r.pick([1, 2]), ids: ["z"], summary: "s" };
  if (pick < 74) return { op: "dispatch_message", title: "T", message: "M", unordered: true };
  if (pick < 77) return test;
  if (pick < 81) return { op: "request_permission" };
  if (pick < 84) return { op: "answer_prompt", value: r.pick(["granted", "denied", "default"]), unordered: true };
  if (pick < 88) return save(r.pick(SOUND_FILES));
  if (pick < 90) return { op: "clear_sound" };
  if (pick < 92) return r.pick([meta, status]);
  if (pick < 94) return { op: "click_notification" };
  if (pick < 96) return { op: "click_close" };
  if (pick < 97) return title(r.pick(["", "Other", "Third"]));
  const set = {};
  for (const [key, options] of [
    ["away", ["no", "hidden", "blurred"]],
    ["secure", [true, false, null]],
    ["activation", [null, { active: true, been: true }, { active: false, been: false }]],
    ["prompt", ["granted", "denied", "default", "throws", "open"]],
    ["resume", ["runs", "stays", "throws", "hangs"]],
    ["element", ["plays", "throws", "rejects"]],
    ["startError", [null, "no start"]],
    ["vibrate", ["works", "absent", "throws"]],
    ["swListing", ["shown", "dropped", "throws", "missing"]],
    ["hint", [true, false]],
    ["storageFull", [true, false]],
  ]) {
    if (r.chance(0.25)) set[key] = r.pick(options);
  }
  if (Object.keys(set).length === 0) set.hint = r.pick([true, false]);
  return world(set);
};

// Many flows run at once in these, and a timer may wake two of them in the same millisecond, so
// every step reads its lines sorted.
for (let seed = 1; seed <= 160; seed += 1) {
  const r = rng(0x5eed0000 + seed);
  const steps = Array.from({ length: r.int(4, 22) }, () => randomStep(r));
  add(
    `random/${String(seed).padStart(3, "0")}`,
    randomSpec(r),
    [init, ...steps, adv(7000)].map((step) => ({ ...step, unordered: true })),
  );
}

// ---- record -----------------------------------------------------------------------------------

const recorded = [];
for (const scenario of scenarios) {
  recorded.push({ ...scenario, lines: await playScenario(scenario) });
}

writeVectors("ui_notify", {
  source:
    "src/ai_intervention_agent/static/js/notification-manager.js, and testNotification in app.js, in the fake browser of _notify_world.mjs",
  defaults: DEFAULTS,
  scenarios: recorded,
});
