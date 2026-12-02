# API map: ui-s8-notify (slice S8)

JavaScript sources of S8 (`slices.md` section 2): `notification-manager.js` (all), `app.js:2352-2377` (`testNotification`), `ios_a2hs_hint.js` (all). `DOMSecurity.createNotification` (`dom-security.js:42`) also belongs here, because only the manager calls it.
Rust: `aiia-ui-core::{notify, sound, fallback_log, ios_hint}`, `aiia-ui-web::{notify, audio}`, `aiia-ui::{notifications, ios_hint}`. The service worker `notification-service-worker.js` stays JavaScript. This slice only registers it.

The Notes column says what each row is:

- **ported**: the behavior is copied and checked against the old script.
- **handle**: a type or field that other slices use.
- **dropped**: no Rust twin, with the reason.

## What the other slices call

All calls go through the seam `Notifier` (`aiia_ui::seams`). `notifications::init` puts the real manager into `Seams.notifier`. Before that, the slot holds `RecordingNotifier`.

| Caller | Old JS | Rust |
| --- | --- | --- |
| S3, new tasks arrive | `notificationManager.dispatchEvent({type: "new_tasks", count, taskIds, summary})` (`multi_task.js:3935`) | `notifier.dispatch(&NotifyEvent::NewTasks { count, task_ids, summary })`. Fire and forget. |
| S3, the page's own hint | `showNewTaskVisualHint(count)` | S3 implements `NewTaskHint::visual(count) -> bool`. The manager calls it when the tab is in front. `true` means the page showed its own hint, so the manager draws no card. |
| S9, start the manager | `settingsApplied.then(() => notificationManager.init())` (`app.js:2502`) | `notifier.init()`. S9 calls it after it applies the stored settings. The registry does not, because `init` binds the listeners that ask for permission, and they must know whether the person turned that off. |
| S9, settings | `notificationManager.updateConfig({...})` (`settings-manager.js:589`) | `notifier.update_config(&ConfigUpdate { ... })`. A field that is `None` keeps its value. |
| S9, status rows | `isSupported`, `permission`, `audioContext.state` (`settings-manager.js:830-866`) | `notifier.status() -> NotifyStatus { supported, permission, service_worker_registered, audio_state }` |
| S9, permission button | `requestPermission()` | `notifier.request_permission() -> LocalFuture<bool>` |
| S9, custom sound | `getCustomSoundMeta`, `saveCustomSoundFromFile(file)`, `clearCustomSound` | `notifier.custom_sound_meta()`, `notifier.save_custom_sound(Rc<dyn SoundFile>) -> Result<SavedSound, SoundError>`, `notifier.clear_custom_sound()`. `SoundError::code()` gives the word that the dialog maps to a message. |
| S9, preview | `notificationManager.playSound(name)` | `notifier.play_sound(Option<&str>) -> LocalFuture<bool>` |
| S4 and S9, test | `testNotification()` (`app.js:2352`), `sendNotification(title, body, {tag, requireInteraction})` | `notifier.run_test()` runs the whole of `testNotification`, status line included. `notifier.send(title, message, &NoticeOptions::tagged(tag)) -> LocalFuture<Vec<ChannelResult>>` is the plain call. |
| S9, the permission event | the `window` event `notification-permission-changed` with `detail.permission` | The manager sends it from `Page::announce_permission`. S9 listens as before. |

## notification-manager.js, top level

| JS | Rust | Notes |
| --- | --- | --- |
| `tOrFallback` | `aiia_ui_core::notify::text_or`, `Inner::text_or` | ported. The translation, unless the table had no entry and a fallback sentence was given. |
| `DEFAULT_NOTIFICATION_SOUND_URL` | `aiia_ui_core::sound::DEFAULT_URL` | ported |
| `AUTO_PERMISSION_REQUEST_LISTENER_OPTIONS` | `ListenOptions { passive: true, once: true }` in `notifications::permission` | ported |
| `AUDIO_RESUME_WAIT_MS` | `notifications::sound::RESUME_WAIT_MS` | ported (300) |
| `AUDIO_UNLOCK_EVENTS` | `notifications::sound::UNLOCK_EVENTS` | ported. `click`, `keydown`, `touchend`. Never `touchstart`. |
| `AUDIO_UNLOCK_LISTENER_OPTIONS` | `ListenOptions { passive: true, once: false }` | ported |
| `CUSTOM_SOUND_LS_KEY` | `aiia_ui_core::sound::STORAGE_KEY` | ported |
| `CUSTOM_SOUND_MAX_BYTES` | `sound::MAX_BYTES` | ported (700 KiB) |
| `CUSTOM_SOUND_MAX_DURATION_S` | `sound::MAX_DURATION_SECONDS` | ported (30) |
| `CUSTOM_SOUND_ALLOWED_MIMES`, `CUSTOM_SOUND_ALLOWED_EXTENSIONS` | `sound::check_file` | ported. The tables are private. |
| `customSoundExtension` | `sound::extension` | ported |
| `customSoundBytes` | `sound::data_uri_bytes`, `sound::data_uri_failure` | ported. The page reads a stored sound by hand because the CSP forbids `fetch` of a data URI. The decoder is `atob` as the HTML standard writes it. |
| `notificationManager` (the instance) | `notifications::Notifications`, installed by `notifications::init` | ported. One manager per page, owned by the context and shut down by the teardown. |
| `window.NotificationManager`, `window.notificationManager` | none | dropped. Rust code reaches the manager through the seam. |

## notification-manager.js, the class

| JS | Rust | Notes |
| --- | --- | --- |
| `constructor`, `config` defaults | `Notifications::new`, `notifications::Config` | ported. The defaults are the same. |
| `config.debug`, `config.barkEnabled` and the other Bark keys | none | dropped. The class stored them and never read them. The Bark settings belong to S9 and the server. |
| `init` | `Notifier::init` (`Inner::init`) | ported. The first call does the work and every call answers with the same promise. Order: permission, listeners, service worker, then audio. |
| `isSupported`, `permission` (fields) | `NotifyStatus` | ported through `status()` |
| `syncPermissionState` | `Inner::sync_permission` | ported |
| `supportsServiceWorkerNotifications` | `System::has_worker_api`, the secure-context check in `register_service_worker` | ported |
| `registerServiceWorker` | `Inner::register_service_worker` | ported. F-038 registers only. Scope `/`. A failure logs `Notification service worker registration failed:`. |
| `bindAutoPermissionRequest`, `addAutoPermissionRequestListeners` | `Inner::bind_auto_permission_request` | ported. `click`, `keydown`, `touchstart`, once and passive. |
| `removeAutoPermissionRequestListeners`, `removeBoundAutoPermissionRequestListeners` | `Inner::remove_auto_permission_listeners` | ported. Dropping the guards removes the listeners. |
| `requestPermission({ requireUserGesture })` | `Inner::request_permission(require_gesture)`, `Notifier::request_permission` | ported. The call to the browser happens inside the handler. A second call while a prompt is open shares its answer. |
| `requestPermission` with a callback (old Safari) | none | dropped. Safari 15 and later answer with a promise. |
| `initAudio` | `Inner::init_audio` | ported |
| `watchAudioUnlock`, `bindAudioUnlock`, `removeAudioUnlock` | `Inner::{watch_audio_unlock, bind_audio_unlock, remove_audio_unlock}` | ported. The listeners follow the state of the context, so Safari's `interrupted` brings them back. |
| `unlockAudio` | `Inner::unlock_audio` | ported. `resume()` is called inside the gesture. |
| `_awaitAudioRunning` | `Inner::await_audio_running` | ported. A page that nobody has used yet answers no without a try. |
| `hasCustomSound` | none | dropped. Nobody outside the class calls it. `custom_sound_meta().is_some()` says the same. |
| `getCustomSoundMeta` | `Notifier::custom_sound_meta` | ported |
| `loadCustomSoundFromStorage` | `Inner::load_custom_sound` | ported. A bad entry is cleared and logged. |
| `saveCustomSoundFromFile` | `Notifier::save_custom_sound` (`Inner::save_custom_sound`) | ported. The result object is a `Result<SavedSound, SoundError>`. The error words are the old ones: `invalid_mime`, `too_large`, `read_failed`, `decode_failed`, `duration_too_long`, `storage_failed`. |
| `saveCustomSoundFromFile` with no file (`no_file`) | none | dropped. A `SoundFile` always exists. |
| `clearCustomSound` | `Notifier::clear_custom_sound` | ported |
| `loadAudioFile` | `Inner::load_audio_file` | ported. The bytes are fetched and decoded. |
| `showNotification` | `Notifications::show_notification` (`Inner::show_notification`) | ported. Returns whether a notification was shown. Otherwise a fallback has spoken. |
| `isElectronHost` | `aiia_ui_core::notify::is_electron_host` | ported |
| `showSystemNotification` | `Inner::{show_system_notification, show_page_notification}` | ported. The service worker first, a page `Notification` when there is none or the host is Electron. |
| `playSound` | `Notifier::play_sound` (`Inner::play_sound`) | ported. Two retries, 500 ms apart, then the fallback. |
| `_createSynthNotificationBuffer` | `Inner::synth_buffer`, `sound::chime_samples` | ported |
| `playSoundFallback` | `Inner::play_sound_fallback` | ported |
| `vibrateFallback` | `Inner::vibrate_fallback`, `VIBRATION` (`200, 100, 200`) | ported |
| `sendNotification` | `Notifier::send` (`Inner::send`) | ported. The web notification and the sound start in this order and run at once. |
| `describeTestResult` | `aiia_ui_core::notify::describe_test_result` | ported |
| `dispatchEvent` | `Notifier::dispatch` | ported for `new_tasks` and `message`. |
| `dispatchEvent` with `event.title` | none | dropped. No sender sets it. The title is always `AI Intervention Agent`. |
| `summarizeNewTask` | `aiia_ui_core::notify::summarize_new_task` | ported |
| `notifyNewTasks` | `Notifications::notify_new_tasks` (`Inner::notify_new_tasks`) | ported |
| `showFallbackNotification` | `Inner::fallback` | ported. Order: toast, title flash, page card when needed, event record. |
| `clearTitleFlash`, `flashTitle` | `Inner::{clear_title_flash, flash_title}` | ported. Six steps, one second apart. |
| `updateConfig` | `Notifier::update_config` | ported |
| `getStatus` | `Notifier::status` | ported without `config`. Nobody reads it. |
| `_getInPageNotificationTimeoutMs` | `aiia_ui_core::notify::in_page_timeout_ms` | ported |
| `showInPageNotification` | `Inner::{show_in_page, close_card}` | ported. The caller's `timeout` key is dropped. No caller sets it. |
| `_collectRecentFallbackEvents` | `fallback_log::recent` | ported |
| `recordFallbackEvent` | `Inner::record_fallback_event`, `fallback_log::{event, record}` | ported. Keeps 49 events from the last week, and the new one. |
| `monitorLocalStorageUsage` | `fallback_log::size_warning` | ported |
| `cleanupLocalStorage` | `Inner::prune_fallback_events`, `fallback_log::prune` | ported. Keeps 20 events from the last day. |
| the options `icon`, `badge`, `url`, `data`, `silent`, `onClick`, any key of the `Notification` constructor | none | dropped. `NoticeOptions` has `tag`, `require_interaction` and `sound`. No caller passes more. |
| `console.debug` lines | none | dropped. They only reach the console of the old page. |
| the event listeners of `source` | none | dropped. The page never set `source`. |

## DOMSecurity.createNotification

| JS | Rust | Notes |
| --- | --- | --- |
| `DOMSecurity.createNotification(title, message, type)` (`dom-security.js:42`) | `notifications::notice::{NoticeView, WebNoticeView}` | ported. The card keeps its class names and its inline styles. `type` is not used by the old function either. |

## app.js

| JS | Rust | Notes |
| --- | --- | --- |
| `testNotification` (`:2352-2377`) | `Notifier::run_test`, `Notifications::run_test`, `Inner::run_test` | ported. It is replayed against the real function. The `catch` branch (`status.testNotifyFailed`) cannot run, because `send` never fails. It is not ported. |

## ios_a2hs_hint.js

The file is one function that runs at load. `aiia_ui::ios_hint::init` starts the hint when the page starts, which is when the old script ran.

| JS | Rust | Notes |
| --- | --- | --- |
| `STORAGE_KEY` | `aiia_ui_core::ios_hint::STORAGE_KEY` | ported |
| `BANNER_ID`, `DISMISS_BTN_ID` | `ios_hint::web` constants | ported |
| `SHOW_DELAY_MS` | `aiia_ui_core::ios_hint::SHOW_DELAY_MS` | ported (1500) |
| `_isStorageAvailable` | `ios_hint::Inner::storage_available` | ported. A write and a removal of `__aiia_ios_a2hs_probe__`. |
| `_isDismissed` | `Inner::is_dismissed`, `ios_hint::dismissed_in_storage` | ported. The flag of the template, then the entry. |
| `_persistDismissToServer` | `Inner::tell_server` | ported. `POST /api/system/ios-a2hs-dismiss`, keepalive, nobody waits. |
| `_setDismissed` | `Inner::set_dismissed`, `ios_hint::dismissed_record` | ported. The flag, the server, then the entry. |
| `_isIosSafari` | `aiia_ui_core::ios_hint::is_ios_safari` | ported |
| `_isAlreadyStandalone` | `Inner::is_standalone`, `Device::{navigator_standalone, display_standalone}` | ported |
| `_getI18nApis`, `_resolveLabel` | `Inner::label`, the seam `Translate` | ported. The page has one table, so the second API (`window.i18n`) is not asked. |
| `_nextFrame` | `Scheduler::next_frame` | ported. The old fallback to a 16 ms timer is what `ManualScheduler` does too. |
| `_removeElement` | `Banner::remove` | ported |
| `_buildBanner` | `ios_hint::web::WebBannerView::open` | ported. The browser test compares its DOM with the old page. |
| `_maybeShow` | `Inner::maybe_show`, `Inner::show` | ported. It checks twice, before and after the wait. |
| the `DOMContentLoaded` branch | `ios_hint::init` | ported. The boot runs the inits when the document is ready. |
| `window.__iosA2hsInternal` | none | dropped. A hook for the old Python tests. The Rust tests reach the code through the hosts. |

## Hooks for the browser test

`aiia_ui::notifications::hooks` exports `s8_init`, `s8_dispatch_new_tasks`, `s8_send`, `s8_play_sound`, `s8_status`, `s8_update_config`, `s8_save_sound`, `s8_clear_sound`, `s8_sound_meta` and `s8_run_test`. They give a test page the calls that S3, S4 and S9 will make. Remove the file when those slices call the manager from their own code. Then change the function `call` of `tools/browser/s8_notify.mjs` to the new entry points.

`node tools/browser/s8_notify.mjs` drives both pages through these calls and through real input, in Chromium and WebKit. The old page is the oracle. The evidence is in `docs/rust-rewrite/frontend/evidence/ui-s8-notify.md`.

The test replaces the browser's audio lock with a stub, because headless Chromium and WebKit never lock audio and report every page as used. The stub keeps a context `suspended` (or `interrupted`) until a trusted `click`, `keydown` (not Escape) or `touchend` handler calls `resume()`. A test of the unlock rules in S9 or S3 must do the same, or run in a headed browser.
