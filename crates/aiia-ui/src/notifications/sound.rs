//! The sound of a notification: the audio context and its unlock, the built-in and the custom
//! sound, playing with its retries, and the fallbacks when playing fails. Replaces `initAudio`,
//! `watchAudioUnlock`, `unlockAudio`, `_awaitAudioRunning`, `playSound`, `playSoundFallback`,
//! `vibrateFallback`, the custom sound methods and the synth buffer of the old class.

use std::rc::Rc;

use aiia_ui_core::fallback_log;
use aiia_ui_core::sound as rules;
use aiia_ui_web::WebError;
use aiia_ui_web::audio::{AudioContext, SoundFile};
use aiia_ui_web::notify::ListenOptions;
use futures_util::future::{Either, select};

use super::wait::{Delay, start};
use super::{Inner, SavedSound, SoundError, SoundMeta, message_of};

/// `AUDIO_RESUME_WAIT_MS`: how long a sound waits for a locked context before it is given up.
const RESUME_WAIT_MS: u32 = 300;

/// The pause between two tries of a sound, and how many times a sound is tried again.
const RETRY_WAIT_MS: u32 = 500;
const RETRIES: u32 = 2;

/// `AUDIO_UNLOCK_EVENTS`: `touchend` and not `touchstart`, because iOS Safari counts only the end
/// of a touch as the gesture that unlocks audio.
const UNLOCK_EVENTS: [&str; 3] = ["click", "keydown", "touchend"];

/// The vibration of a notification: 200 ms on, 100 off, 200 on.
pub(super) const VIBRATION: [u32; 3] = [200, 100, 200];

impl Inner {
    pub(super) fn context(&self) -> Option<Rc<dyn AudioContext>> {
        self.state.borrow().audio.context.clone()
    }

    /// `initAudio`.
    pub(super) async fn init_audio(self: Rc<Self>) {
        let context = match self.hosts.audio.create_context() {
            Ok(Some(context)) => context,
            Ok(None) => return,
            Err(error) => {
                self.warn(
                    "Audio system initialization failed:",
                    Some(&message_of(&error)),
                );
                self.state.borrow_mut().config.sound_enabled = false;
                return;
            }
        };
        self.state.borrow_mut().audio.context = Some(context);
        self.watch_audio_unlock();

        self.load_audio_file("default", rules::DEFAULT_URL).await;
        let loaded = self.state.borrow().audio.buffers.contains_key("default");
        if !loaded {
            let synth = self.synth_buffer();
            self.state.borrow_mut().audio.synth = synth;
        }
        self.load_custom_sound().await;
    }

    /// `loadAudioFile`: fetch a sound, decode it and keep it under `name`.
    async fn load_audio_file(&self, name: &str, url: &str) -> bool {
        let Some(context) = self.context() else {
            return false;
        };
        let decoded = async {
            let bytes = self.hosts.audio.fetch_bytes(url).await?;
            context.decode(&bytes).await
        }
        .await;
        match decoded {
            Ok(buffer) => {
                self.state
                    .borrow_mut()
                    .audio
                    .buffers
                    .insert(name.to_owned(), buffer);
                true
            }
            Err(error) => {
                self.warn(
                    &format!("Audio file load failed {name}:"),
                    Some(&message_of(&error)),
                );
                false
            }
        }
    }

    /// `_createSynthNotificationBuffer`.
    fn synth_buffer(&self) -> Option<Rc<dyn aiia_ui_web::audio::Buffer>> {
        let context = self.context()?;
        let rate = context.sample_rate();
        context
            .create_buffer(&rules::chime_samples(rate), rate)
            .ok()
    }

    /// `watchAudioUnlock`: keep the unlock listeners on while the context does not run. They go
    /// when it runs and come back when it stops, as Safari does when another app takes the audio.
    fn watch_audio_unlock(self: &Rc<Self>) {
        let Some(context) = self.context().filter(|_| self.live()) else {
            return;
        };
        let watched = self.state.borrow().audio.state_watched;
        if !watched {
            self.state.borrow_mut().audio.state_watched = true;
            let weak = Rc::downgrade(self);
            let watcher = Rc::clone(&context);
            let handler: Rc<dyn Fn()> = Rc::new(move || {
                let Some(inner) = weak.upgrade().filter(|inner| inner.live()) else {
                    return;
                };
                if watcher.state() == "running" {
                    inner.remove_audio_unlock();
                } else {
                    inner.bind_audio_unlock();
                }
            });
            if let Ok(guard) = context.on_state_change(handler) {
                self.state.borrow_mut().audio.state_guard = Some(guard);
            }
        }
        if context.state() != "running" {
            self.bind_audio_unlock();
        }
    }

    fn bind_audio_unlock(self: &Rc<Self>) {
        if !self.live() || self.state.borrow().audio.unlock.is_some() || self.context().is_none() {
            return;
        }
        let weak = Rc::downgrade(self);
        let handler: Rc<dyn Fn()> = Rc::new(move || {
            if let Some(inner) = weak.upgrade().filter(|inner| inner.live()) {
                let spawner = Rc::clone(&inner.spawner);
                let _ = start(&*spawner, async move { inner.unlock_audio().await });
            }
        });
        let options = ListenOptions {
            passive: true,
            once: false,
        };
        let mut guards = Vec::new();
        for kind in UNLOCK_EVENTS {
            if let Ok(guard) = self
                .hosts
                .page
                .listen_document(kind, options, Rc::clone(&handler))
            {
                guards.push(guard);
            }
        }
        self.state.borrow_mut().audio.unlock = Some(guards);
    }

    fn remove_audio_unlock(&self) {
        let guards = self.state.borrow_mut().audio.unlock.take();
        drop(guards);
    }

    /// `unlockAudio`: resume the context inside the gesture, and take the listeners off once it
    /// runs. A gesture that the browser does not count leaves them on for the next one.
    async fn unlock_audio(self: Rc<Self>) -> bool {
        let Some(context) = self.context() else {
            return false;
        };
        if context.state() != "running" && context.resume().await.is_err() {
            return false;
        }
        if context.state() != "running" {
            return false;
        }
        self.remove_audio_unlock();
        true
    }

    /// `_awaitAudioRunning`: resume a context that does not run, and say whether it runs, but wait
    /// no longer than [`RESUME_WAIT_MS`]. A context that the browser keeps locked never answers
    /// `resume()`, and a sound that waited for it would play late. Before the person has used the
    /// page the answer is no, without a try: a try only makes the browser log a warning.
    async fn await_audio_running(&self, context: &Rc<dyn AudioContext>) -> Result<bool, WebError> {
        if context.state() == "running" {
            return Ok(true);
        }
        if self.hosts.page.has_been_active() == Some(false) {
            return Ok(false);
        }
        let waited = Delay::new(&*self.scheduler, RESUME_WAIT_MS);
        match select(context.resume(), waited).await {
            Either::Left((resumed, _timer)) => resumed?,
            Either::Right(((), _resume)) => {}
        }
        Ok(context.state() == "running")
    }

    /// `playSound(name)`: whether a sound was started. `None` plays the custom sound when there is
    /// one and the built-in sound otherwise.
    pub(super) async fn play_sound(self: Rc<Self>, name: Option<String>, retry: u32) -> bool {
        let config = self.config();
        if !config.enabled || !config.sound_enabled || config.sound_mute {
            return false;
        }
        let name = name.unwrap_or_else(|| {
            if self.state.borrow().audio.buffers.contains_key("custom") {
                "custom".to_owned()
            } else {
                "default".to_owned()
            }
        });

        let Some(context) = self.context() else {
            self.warn("Audio context not initialized; trying fallback", None);
            self.record_fallback_event(
                "audio",
                fallback_log::audio_data("no_audio_context", None, &name),
            );
            return self.play_sound_fallback(&name);
        };

        // `interrupted` is Safari's word for a context that another app took the audio from.
        let state = context.state();
        if state == "suspended" || state == "interrupted" {
            let running = match self.await_audio_running(&context).await {
                Ok(running) => running,
                Err(error) => {
                    let message = message_of(&error);
                    self.warn("Resume audio context failed:", Some(&message));
                    self.record_fallback_event(
                        "audio",
                        fallback_log::audio_data("resume_failed", Some(&message), &name),
                    );
                    return self.play_sound_fallback(&name);
                }
            };
            if !running {
                // The sound is given up. One started now would be held and play at the unlock,
                // long after the request that it announces.
                self.record_fallback_event(
                    "audio",
                    fallback_log::audio_data("audio_locked", None, &name),
                );
                return false;
            }
        }

        let buffer = self.state.borrow().audio.buffers.get(&name).cloned();
        let Some(buffer) = buffer else {
            self.warn(&format!("Audio file not found: {name}"), None);
            if name != "default" {
                return Box::pin(self.play_sound(Some("default".to_owned()), retry)).await;
            }
            self.record_fallback_event(
                "audio",
                fallback_log::audio_data("buffer_not_found", None, &name),
            );
            return self.play_sound_fallback(&name);
        };

        match context.play(&*buffer, rules::clamp_volume(config.sound_volume)) {
            Ok(()) => true,
            Err(error) => {
                let message = message_of(&error);
                self.log_error("Play sound failed:", Some(&message));
                self.record_fallback_event(
                    "audio",
                    fallback_log::audio_data("playback_failed", Some(&message), &name),
                );
                if retry < RETRIES {
                    Delay::new(&*self.scheduler, RETRY_WAIT_MS).await;
                    if !self.live() {
                        return false;
                    }
                    return Box::pin(self.play_sound(Some(name), retry + 1)).await;
                }
                self.play_sound_fallback(&name)
            }
        }
    }

    /// `playSoundFallback`: the built-in chime when the context runs, else an `<audio>` element,
    /// else vibration.
    fn play_sound_fallback(self: &Rc<Self>, name: &str) -> bool {
        let volume = rules::clamp_volume(self.config().sound_volume);
        let synth = self.state.borrow().audio.synth.clone();
        // Only on a context that runs. A buffer started on a locked one would play at the unlock.
        if let (Some(context), Some(synth)) = (self.context(), synth)
            && context.state() == "running"
        {
            match context.play(&*synth, volume) {
                Ok(()) => return true,
                Err(error) => {
                    self.warn(
                        "Synth notification sound failed:",
                        Some(&message_of(&error)),
                    );
                }
            }
        }

        let url = if name == "default" {
            rules::DEFAULT_URL.to_owned()
        } else {
            format!("/sounds/{name}.mp3")
        };
        match self.hosts.audio.play_element(&url, volume) {
            Ok(played) => {
                let inner = Rc::clone(self);
                let _ = start(&*self.spawner, async move {
                    if played.await.is_err() && inner.live() {
                        inner.vibrate_fallback();
                    }
                });
                true
            }
            Err(_) => self.vibrate_fallback(),
        }
    }

    /// `vibrateFallback`.
    pub(super) fn vibrate_fallback(&self) -> bool {
        if self.config().mobile_vibrate && self.hosts.page.can_vibrate() {
            match self.hosts.page.vibrate(&VIBRATION) {
                Ok(()) => return true,
                Err(error) => self.warn("Vibration alert failed:", Some(&message_of(&error))),
            }
        }
        false
    }

    /// `getCustomSoundMeta`.
    pub(super) fn custom_sound_meta(&self) -> Option<SoundMeta> {
        rules::stored_meta(self.store.get(rules::STORAGE_KEY).as_deref())
    }

    /// `loadCustomSoundFromStorage`: decode the kept sound. A record that cannot be read is
    /// cleared.
    pub(super) async fn load_custom_sound(&self) -> bool {
        let Some(context) = self.context() else {
            return false;
        };
        let stored = self.store.get(rules::STORAGE_KEY);
        match rules::read_stored(stored.as_deref()) {
            rules::Stored::Missing => {
                self.state.borrow_mut().audio.buffers.remove("custom");
                false
            }
            rules::Stored::NotJson => {
                self.warn(
                    "Custom sound localStorage entry not valid JSON; clearing",
                    None,
                );
                self.clear_custom_sound();
                false
            }
            rules::Stored::NoData => {
                self.clear_custom_sound();
                false
            }
            rules::Stored::Data { uri } => {
                let decoded = match rules::data_uri_bytes(&uri) {
                    Some(bytes) => context.decode(&bytes).await,
                    None => Err(WebError::Js(rules::data_uri_failure(&uri).to_owned())),
                };
                let mut state = self.state.borrow_mut();
                match decoded {
                    Ok(buffer) => {
                        state.audio.buffers.insert("custom".to_owned(), buffer);
                        true
                    }
                    Err(error) => {
                        state.audio.buffers.remove("custom");
                        drop(state);
                        self.warn("Custom sound decode failed:", Some(&message_of(&error)));
                        false
                    }
                }
            }
        }
    }

    /// `saveCustomSoundFromFile`.
    pub(super) async fn save_custom_sound(
        self: Rc<Self>,
        file: Rc<dyn SoundFile>,
    ) -> Result<SavedSound, SoundError> {
        let name = file.name();
        let size = file.size();
        let mime =
            rules::check_file(&name, &file.mime(), size).map_err(|refusal| match refusal {
                rules::Refusal::InvalidMime { mime } => SoundError::InvalidMime { mime },
                rules::Refusal::TooLarge { size } => SoundError::TooLarge {
                    size,
                    max_bytes: rules::MAX_BYTES,
                },
            })?;

        let uri = match file.read_data_uri().await {
            Ok(uri) if uri.starts_with("data:") => uri,
            _ => return Err(SoundError::ReadFailed),
        };

        // A trial decode, before anything is stored, so a file that cannot play is not kept.
        if let Some(context) = self.context() {
            let decoded = match rules::data_uri_bytes(&uri) {
                Some(bytes) => context.decode(&bytes).await,
                None => Err(WebError::Js(rules::data_uri_failure(&uri).to_owned())),
            };
            let buffer = decoded.map_err(|error| SoundError::DecodeFailed {
                detail: Some(message_of(&error)),
            })?;
            let duration = buffer.duration();
            if duration > rules::MAX_DURATION_SECONDS {
                return Err(SoundError::DurationTooLong {
                    duration,
                    max_duration: rules::MAX_DURATION_SECONDS,
                });
            }
        }

        let meta = SoundMeta {
            name: rules::upload_name(&name),
            mime,
            size: rules::upload_size(size),
        };
        let uploaded_at = self.clock.now_ms();
        let record = rules::stored_text(&meta, uploaded_at, &uri);
        if !self.store.set(rules::STORAGE_KEY, &record) {
            return Err(SoundError::StorageFailed);
        }
        // Without an audio context nothing decodes, so the record that was just written goes
        // again and the save fails. The old page does the same.
        if !self.load_custom_sound().await {
            self.clear_custom_sound();
            return Err(SoundError::DecodeFailed { detail: None });
        }
        Ok(SavedSound { meta, uploaded_at })
    }

    /// `clearCustomSound`.
    pub(super) fn clear_custom_sound(&self) {
        self.store.remove(rules::STORAGE_KEY);
        self.state.borrow_mut().audio.buffers.remove("custom");
    }
}
