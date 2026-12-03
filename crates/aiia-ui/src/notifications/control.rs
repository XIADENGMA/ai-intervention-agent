//! The notification manager as the settings dialog uses it: [`NotifyControl`] over
//! [`Notifications`].
//!
//! The dialog speaks in its own types. [`NotificationConfig`] carries every key that the old
//! `updateConfig` took, and the manager keeps the ones it reads. The permission is the three-way
//! word of the status rows. A sound that was chosen in a file box comes as a [`PickedFile`].

use std::rc::Rc;

use aiia_ui_core::notify::describe_test_result;
use aiia_ui_core::settings_rules::NotificationConfig;
use aiia_ui_core::settings_rules::status::Permission as RowPermission;
use aiia_ui_web::audio::WebSoundFile;
use aiia_ui_web::notify::Permission;

use super::{ConfigUpdate, NoticeOptions, Notifications};
use crate::seams::{
    CustomSoundMeta, LocalFuture, Notifier, NotifyControl, PickedFile, SoundSave, TestOutcome,
};

/// The tag of the test notification of the dialog (`settings-manager.js:1670`). A newer test
/// replaces an older one.
const TEST_TAG: &str = "settings-test";

impl From<&NotificationConfig> for ConfigUpdate {
    /// The keys of `notificationManager.config` that the dialog sets. The Bark keys are not in
    /// the update: the old class stored them and never read them. `timeout` and `icon` are not
    /// settings, so they keep their value.
    fn from(config: &NotificationConfig) -> Self {
        Self {
            enabled: Some(config.enabled),
            web_enabled: Some(config.web_enabled),
            sound_enabled: Some(config.sound_enabled),
            sound_volume: Some(config.sound_volume),
            sound_mute: Some(config.sound_mute),
            auto_request_permission: Some(config.auto_request_permission),
            timeout: None,
            icon: None,
            mobile_optimized: Some(config.mobile_optimized),
            mobile_vibrate: Some(config.mobile_vibrate),
        }
    }
}

/// `Notification.permission` as the rows of the dialog tell it apart.
fn row_permission(permission: Permission) -> RowPermission {
    match permission {
        Permission::Granted => RowPermission::Granted,
        Permission::Denied => RowPermission::Denied,
        Permission::Default => RowPermission::Other,
    }
}

impl NotifyControl for Notifications {
    fn update_config(&self, config: &NotificationConfig) {
        Notifier::update_config(self, &ConfigUpdate::from(config));
    }

    fn is_supported(&self) -> bool {
        Notifier::status(self).supported
    }

    fn permission(&self) -> RowPermission {
        row_permission(Notifier::status(self).permission)
    }

    fn audio_state(&self) -> Option<String> {
        Notifier::status(self).audio_state
    }

    /// `sendNotification` never throws, so the answer is always `Ok`. The hint is the sentence of
    /// the fallback that spoke, and a blank one is none.
    fn send_test(&self, title: &str, body: &str) -> LocalFuture<Result<TestOutcome, String>> {
        let sent = Notifier::send(self, title, body, &NoticeOptions::tagged(TEST_TAG));
        Box::pin(async move {
            let outcome = describe_test_result(&sent.await);
            Ok(TestOutcome {
                ok: outcome.ok,
                hint: Some(outcome.hint).filter(|hint| !hint.is_empty()),
            })
        })
    }

    fn custom_sound(&self) -> Option<CustomSoundMeta> {
        Notifier::custom_sound_meta(self).map(|meta| CustomSoundMeta {
            name: meta.name,
            size: meta.size,
        })
    }

    /// A rejected file is an answer, so it comes back as [`SoundSave::Failed`] with the code that
    /// the dialog turns into words. `Err` stays for a call that threw, which here is a pick that
    /// holds no file.
    fn save_custom_sound(&self, file: PickedFile) -> LocalFuture<Result<SoundSave, String>> {
        let Some(file) = file.file else {
            return Box::pin(std::future::ready(Err(
                "The chosen file is missing".to_owned()
            )));
        };
        let saved = Notifier::save_custom_sound(self, Rc::new(WebSoundFile::new(file)));
        Box::pin(async move {
            Ok(match saved.await {
                Ok(_) => SoundSave::Saved,
                Err(error) => SoundSave::Failed(error.code().to_owned()),
            })
        })
    }

    /// `playSound("custom")`. A sound that cannot play is not an error for the dialog.
    fn play_custom_sound(&self) -> LocalFuture<()> {
        let played = Notifier::play_sound(self, Some("custom"));
        Box::pin(async move {
            let _ = played.await;
        })
    }

    fn clear_custom_sound(&self) {
        Notifier::clear_custom_sound(self);
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use aiia_ui_core::settings_rules::Settings;
    use aiia_ui_core::sound::STORAGE_KEY;
    use aiia_ui_web::spawn::Spawner;
    use leptos::reactive::owner::Owner;

    use super::*;
    use crate::app_ctx::{AppCtx, Handles};
    use crate::notifications::doubles::Fakes;
    use crate::seams::doubles::EchoTranslate;

    /// A manager over the fakes of the browser, as the dialog reaches it.
    struct Rig {
        _owner: Owner,
        ctx: AppCtx,
        handles: Handles,
        manager: Notifications,
    }

    impl Rig {
        fn new(setup: impl FnOnce(&Fakes)) -> Rig {
            let owner = Owner::new();
            let (ctx, handles) = owner.with(AppCtx::for_tests);
            let fakes = Fakes::new();
            setup(&fakes);
            let manager = Notifications::new(ctx, fakes.hosts());
            Rig {
                _owner: owner,
                ctx,
                handles,
                manager,
            }
        }

        /// Run a future that the manager gave until it is done.
        fn run<T: 'static>(&self, future: LocalFuture<T>) -> T {
            let slot = Rc::new(RefCell::new(None));
            let sink = Rc::clone(&slot);
            self.handles.spawner.spawn(Box::pin(async move {
                *sink.borrow_mut() = Some(future.await);
            }));
            self.handles.settle();
            slot.borrow_mut().take().expect("the future finished")
        }
    }

    #[test]
    fn the_update_takes_each_key_the_manager_reads_and_leaves_the_rest() {
        let config = Settings::default().notification_config();
        let update = ConfigUpdate::from(&config);
        assert_eq!(update.enabled, Some(config.enabled));
        assert_eq!(update.web_enabled, Some(config.web_enabled));
        assert_eq!(update.sound_enabled, Some(config.sound_enabled));
        assert_eq!(update.sound_volume, Some(config.sound_volume));
        assert_eq!(update.sound_mute, Some(config.sound_mute));
        assert_eq!(
            update.auto_request_permission,
            Some(config.auto_request_permission)
        );
        assert_eq!(update.mobile_optimized, Some(config.mobile_optimized));
        assert_eq!(update.mobile_vibrate, Some(config.mobile_vibrate));
        assert_eq!(update.timeout, None);
        assert_eq!(update.icon, None);
    }

    #[test]
    fn a_new_setting_reaches_the_manager_and_the_old_ones_stay() {
        let rig = Rig::new(|_| {});
        let mut config = Settings::default().notification_config();
        config.sound_volume = 0.25;
        config.sound_mute = true;
        NotifyControl::update_config(&rig.manager, &config);
        let held = rig.manager.inner.config();
        assert_eq!(held.sound_volume, 0.25);
        assert!(held.sound_mute);
        assert_eq!(held.timeout, 5000.0);
    }

    #[test]
    fn the_permission_rows_tell_default_from_the_other_two() {
        assert_eq!(row_permission(Permission::Granted), RowPermission::Granted);
        assert_eq!(row_permission(Permission::Denied), RowPermission::Denied);
        assert_eq!(row_permission(Permission::Default), RowPermission::Other);
    }

    #[test]
    fn the_dialog_reads_support_permission_and_audio_from_the_manager() {
        let rig = Rig::new(|fakes| fakes.system.permission.set(Permission::Granted));
        assert!(NotifyControl::is_supported(&rig.manager));
        assert_eq!(
            NotifyControl::permission(&rig.manager),
            RowPermission::Granted
        );
        assert_eq!(NotifyControl::audio_state(&rig.manager), None);
        let rig = Rig::new(|fakes| fakes.system.api.set(false));
        assert!(!NotifyControl::is_supported(&rig.manager));
        assert_eq!(
            NotifyControl::permission(&rig.manager),
            RowPermission::Denied
        );
    }

    #[test]
    fn a_test_notification_that_could_not_be_shown_says_why() {
        let rig = Rig::new(|fakes| fakes.system.api.set(false));
        let text = Rc::new(EchoTranslate::default());
        text.texts.borrow_mut().insert(
            "status.notifFallbackUnsupported".to_owned(),
            "This browser cannot show notifications".to_owned(),
        );
        rig.ctx.update_seams(|seams| seams.translate = text.clone());
        let outcome = rig
            .run(rig.manager.send_test("Title", "Body"))
            .expect("sendNotification never throws");
        assert!(!outcome.ok);
        assert_eq!(
            outcome.hint.as_deref(),
            Some("This browser cannot show notifications")
        );
    }

    #[test]
    fn a_test_notification_without_a_hint_has_none() {
        let rig = Rig::new(|fakes| fakes.system.api.set(false));
        // The translator hands the key back, which is not a sentence.
        let outcome = rig
            .run(rig.manager.send_test("Title", "Body"))
            .expect("sendNotification never throws");
        assert_eq!(
            outcome,
            TestOutcome {
                ok: false,
                hint: None
            }
        );
    }

    #[test]
    fn the_custom_sound_of_the_dialog_is_the_record_of_the_manager() {
        let rig = Rig::new(|_| {});
        assert_eq!(NotifyControl::custom_sound(&rig.manager), None);
        rig.ctx.local().set(
            STORAGE_KEY,
            r#"{"name":"ding.mp3","mime":"audio/mpeg","size":2048,"dataUri":"data:audio/mpeg;base64,AAAA"}"#,
        );
        assert_eq!(
            NotifyControl::custom_sound(&rig.manager),
            Some(CustomSoundMeta {
                name: "ding.mp3".to_owned(),
                size: 2048.0
            })
        );
        NotifyControl::clear_custom_sound(&rig.manager);
        assert_eq!(NotifyControl::custom_sound(&rig.manager), None);
        assert!(rig.ctx.local().get(STORAGE_KEY).is_none());
    }

    #[test]
    fn a_pick_that_holds_no_file_is_a_call_that_threw() {
        let rig = Rig::new(|_| {});
        let pick = PickedFile {
            name: "ding.mp3".to_owned(),
            size: 10.0,
            mime: "audio/mpeg".to_owned(),
            file: None,
        };
        let answer = rig.run(NotifyControl::save_custom_sound(&rig.manager, pick));
        assert!(answer.is_err());
        assert_eq!(rig.ctx.local().get(STORAGE_KEY), None);
    }
}
