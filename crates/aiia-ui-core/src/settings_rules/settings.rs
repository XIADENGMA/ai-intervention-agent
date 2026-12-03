//! The notification settings: the object, where it comes from, what is stored and what is sent.

use serde_json::{Map, Value};

use crate::i18n::Params;
use crate::image_rules::Level;
use crate::jscompat::{self, JsValue};

use super::bark::{BarkOptions, BarkValue, Field, Spelling, option_by_id};
use super::{Notice, Say, js_number};

/// The key under which the page keeps its copy in `localStorage`.
pub const STORAGE_KEY: &str = "ai-intervention-agent-settings";
pub const DEFAULT_BARK_URL: &str = "https://api.day.app/push";
pub const DEFAULT_BARK_URL_TEMPLATE: &str = "{base_url}/?task_id={task_id}";
/// The volume of the sounds, in percent.
pub const DEFAULT_SOUND_VOLUME: f64 = 80.0;

/// `_barkUrlOrDefault`: a blank Push URL, or one that is no text, is the default one. The server
/// keeps what it is given: with no URL it sends nothing. Whitespace alone is blank, because the
/// server strips a URL and a URL of spaces would be no URL at all.
pub fn url_or_default(value: &JsValue) -> String {
    text_or_default(value, DEFAULT_BARK_URL)
}

/// `_barkUrlTemplateOrDefault`: the same for the link template. With no template the server adds
/// no link, so the page never hands it a blank one.
pub fn url_template_or_default(value: &JsValue) -> String {
    text_or_default(value, DEFAULT_BARK_URL_TEMPLATE)
}

fn text_or_default(value: &JsValue, default: &str) -> String {
    match value {
        JsValue::String(text) if !jscompat::trim(text).is_empty() => {
            jscompat::trim(text).to_owned()
        }
        _ => default.to_owned(),
    }
}

/// The names of the values of the settings in one spelling.
struct Names {
    enabled: &'static str,
    web_enabled: &'static str,
    auto_request_permission: &'static str,
    sound_enabled: &'static str,
    sound_mute: &'static str,
    sound_volume: &'static str,
    mobile_optimized: &'static str,
    mobile_vibrate: &'static str,
    bark_enabled: &'static str,
    bark_url: &'static str,
    bark_device_key: &'static str,
    bark_icon: &'static str,
    bark_action: &'static str,
    bark_url_template: &'static str,
}

/// The page: `soundVolume`.
const PAGE: Names = Names {
    enabled: "enabled",
    web_enabled: "webEnabled",
    auto_request_permission: "autoRequestPermission",
    sound_enabled: "soundEnabled",
    sound_mute: "soundMute",
    sound_volume: "soundVolume",
    mobile_optimized: "mobileOptimized",
    mobile_vibrate: "mobileVibrate",
    bark_enabled: "barkEnabled",
    bark_url: "barkUrl",
    bark_device_key: "barkDeviceKey",
    bark_icon: "barkIcon",
    bark_action: "barkAction",
    bark_url_template: "barkUrlTemplate",
};

/// The server and the configuration file: `sound_volume`.
const SERVER: Names = Names {
    enabled: "enabled",
    web_enabled: "web_enabled",
    auto_request_permission: "auto_request_permission",
    sound_enabled: "sound_enabled",
    sound_mute: "sound_mute",
    sound_volume: "sound_volume",
    mobile_optimized: "mobile_optimized",
    mobile_vibrate: "mobile_vibrate",
    bark_enabled: "bark_enabled",
    bark_url: "bark_url",
    bark_device_key: "bark_device_key",
    bark_icon: "bark_icon",
    bark_action: "bark_action",
    bark_url_template: "bark_url_template",
};

/// The notification settings, as the page holds them.
#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    pub enabled: bool,
    pub web_enabled: bool,
    pub auto_request_permission: bool,
    pub sound_enabled: bool,
    pub sound_mute: bool,
    /// In percent. A box that is not a number leaves NaN here, as it did on the old page.
    pub sound_volume: f64,
    pub mobile_optimized: bool,
    pub mobile_vibrate: bool,
    pub bark_enabled: bool,
    pub bark_url: String,
    pub bark_device_key: String,
    pub bark_icon: String,
    pub bark_action: String,
    pub bark_url_template: String,
    pub bark: BarkOptions,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            enabled: true,
            web_enabled: true,
            auto_request_permission: true,
            sound_enabled: true,
            sound_mute: false,
            sound_volume: DEFAULT_SOUND_VOLUME,
            mobile_optimized: true,
            mobile_vibrate: true,
            bark_enabled: false,
            bark_url: DEFAULT_BARK_URL.to_owned(),
            bark_device_key: String::new(),
            bark_icon: String::new(),
            bark_action: "none".to_owned(),
            bark_url_template: DEFAULT_BARK_URL_TEMPLATE.to_owned(),
            bark: BarkOptions::default(),
        }
    }
}

impl Settings {
    /// The settings in an object, in one spelling. A value that is missing, `null` or of another
    /// type than its default is the default. The two URLs are blank-or-default, and the Bark
    /// options go through their readers.
    pub fn from_object(map: &Map<String, Value>, spelling: Spelling) -> Settings {
        let names = match spelling {
            Spelling::Page => &PAGE,
            Spelling::Server => &SERVER,
        };
        let defaults = Settings::default();
        let flag = |name: &str, default: bool| match map.get(name) {
            Some(Value::Bool(on)) => *on,
            _ => default,
        };
        let text = |name: &str, default: &str| match map.get(name) {
            Some(Value::String(text)) => text.clone(),
            _ => default.to_owned(),
        };
        let any = |name: &str| map.get(name).map_or(JsValue::Undefined, JsValue::from);
        Settings {
            enabled: flag(names.enabled, defaults.enabled),
            web_enabled: flag(names.web_enabled, defaults.web_enabled),
            auto_request_permission: flag(
                names.auto_request_permission,
                defaults.auto_request_permission,
            ),
            sound_enabled: flag(names.sound_enabled, defaults.sound_enabled),
            sound_mute: flag(names.sound_mute, defaults.sound_mute),
            sound_volume: match map.get(names.sound_volume) {
                Some(Value::Number(number)) => number.as_f64().unwrap_or(defaults.sound_volume),
                _ => defaults.sound_volume,
            },
            mobile_optimized: flag(names.mobile_optimized, defaults.mobile_optimized),
            mobile_vibrate: flag(names.mobile_vibrate, defaults.mobile_vibrate),
            bark_enabled: flag(names.bark_enabled, defaults.bark_enabled),
            bark_url: url_or_default(&any(names.bark_url)),
            bark_device_key: text(names.bark_device_key, &defaults.bark_device_key),
            bark_icon: text(names.bark_icon, &defaults.bark_icon),
            bark_action: text(names.bark_action, &defaults.bark_action),
            bark_url_template: url_template_or_default(&any(names.bark_url_template)),
            bark: BarkOptions::from_source(any, spelling),
        }
    }

    /// The `config` of the answer of `/api/get-notification-config`. `None` for a missing or null
    /// `config`, where the old page failed on the first property and fell back to the saved copy.
    /// Any other value that is no object has no property, so it gives the defaults.
    pub fn from_server(config: &Value) -> Option<Settings> {
        match config {
            Value::Null => None,
            Value::Object(map) => Some(Settings::from_object(map, Spelling::Server)),
            _ => Some(Settings::from_object(&Map::new(), Spelling::Server)),
        }
    }

    /// The saved copy: a text that holds JSON. `None` when it does not parse.
    pub fn from_storage(text: &str) -> Option<Settings> {
        match jscompat::parse_json(text).ok()? {
            Value::Object(map) => Some(Settings::from_object(&map, Spelling::Page)),
            _ => Some(Settings::from_object(&Map::new(), Spelling::Page)),
        }
    }

    /// The settings that an answer of `/api/get-notification-config` gives: a `success` that has
    /// a `config`. Any other answer gives none, and the page goes on to the saved copy.
    pub fn from_answer(answer: &Value) -> Option<Settings> {
        let Value::Object(map) = answer else {
            return None;
        };
        if map.get("status") != Some(&Value::String("success".to_owned())) {
            return None;
        }
        Settings::from_server(map.get("config")?)
    }

    /// The message of the `TypeError` that Chrome throws while the old script reads this answer,
    /// or `None` when the read does not throw. The script reads `status` of the answer, and of a
    /// `success` it then reads `enabled` of `config`. A `null` answer fails on the first read, and
    /// a `config` that is missing or `null` fails on the second. The page logs the message as a
    /// warning and goes on to the saved copy, which [`Settings::from_answer`] does too.
    pub fn server_read_error(answer: &Value) -> Option<&'static str> {
        match answer {
            Value::Null => Some(NULL_ANSWER_REASON),
            Value::Object(map)
                if map.get("status") == Some(&Value::String("success".to_owned())) =>
            {
                match map.get("config") {
                    None => Some("Cannot read properties of undefined (reading 'enabled')"),
                    Some(Value::Null) => Some("Cannot read properties of null (reading 'enabled')"),
                    Some(_) => None,
                }
            }
            _ => None,
        }
    }

    /// `loadSettings`. `server` is the JSON of the answer of `/api/get-notification-config`, or
    /// `None` when the call failed, was not ok or had no JSON. `stored` is what `localStorage`
    /// gave, or `None` for no entry and for a read that failed. The server comes first, then the
    /// saved copy, then the defaults.
    pub fn load(server: Option<&Value>, stored: Option<&str>) -> Settings {
        if let Some(settings) = server.and_then(Settings::from_answer) {
            return settings;
        }
        if let Some(text) = stored
            && !text.is_empty()
            && let Some(settings) = Settings::from_storage(text)
        {
            return settings;
        }
        Settings::default()
    }

    /// The settings as the page writes them, under the names of the page.
    pub fn to_json(&self) -> Map<String, Value> {
        let mut map = Map::new();
        let mut put = |name: &str, value: Value| {
            map.insert(name.to_owned(), value);
        };
        put(PAGE.enabled, Value::Bool(self.enabled));
        put(PAGE.web_enabled, Value::Bool(self.web_enabled));
        put(
            PAGE.auto_request_permission,
            Value::Bool(self.auto_request_permission),
        );
        put(PAGE.sound_enabled, Value::Bool(self.sound_enabled));
        put(PAGE.sound_mute, Value::Bool(self.sound_mute));
        put(PAGE.sound_volume, js_number(self.sound_volume));
        put(PAGE.mobile_optimized, Value::Bool(self.mobile_optimized));
        put(PAGE.mobile_vibrate, Value::Bool(self.mobile_vibrate));
        put(PAGE.bark_enabled, Value::Bool(self.bark_enabled));
        put(PAGE.bark_url, Value::String(self.bark_url.clone()));
        put(
            PAGE.bark_device_key,
            Value::String(self.bark_device_key.clone()),
        );
        put(PAGE.bark_icon, Value::String(self.bark_icon.clone()));
        put(PAGE.bark_action, Value::String(self.bark_action.clone()));
        put(
            PAGE.bark_url_template,
            Value::String(self.bark_url_template.clone()),
        );
        self.bark.write_json(&mut map);
        map
    }

    /// `JSON.stringify(settings)`: the text that goes into `localStorage`.
    pub fn storage_text(&self) -> String {
        Value::Object(self.to_json()).to_string()
    }

    /// The settings that go to `/api/update-notification-config`. A blank URL or template is the
    /// default. The Bark options are as the readers left them, so one wrong value cannot make the
    /// server refuse the whole save.
    pub fn backend_body(&self) -> Map<String, Value> {
        let mut body = self.clone();
        body.bark_url = url_or_default(&JsValue::String(self.bark_url.clone()));
        body.bark_url_template =
            url_template_or_default(&JsValue::String(self.bark_url_template.clone()));
        body.to_json()
    }

    /// `JSON.stringify` of [`Settings::backend_body`].
    pub fn backend_text(&self) -> String {
        Value::Object(self.backend_body()).to_string()
    }

    /// The part of the settings that the notification manager of the page takes
    /// (`applySettings`).
    pub fn notification_config(&self) -> NotificationConfig {
        NotificationConfig {
            enabled: self.enabled,
            web_enabled: self.web_enabled,
            auto_request_permission: self.auto_request_permission,
            sound_enabled: self.sound_enabled,
            sound_mute: self.sound_mute,
            sound_volume: self.sound_volume / 100.0,
            mobile_optimized: self.mobile_optimized,
            mobile_vibrate: self.mobile_vibrate,
            bark_enabled: self.bark_enabled,
            bark_url: self.bark_url.clone(),
            bark_device_key: self.bark_device_key.clone(),
            bark_icon: self.bark_icon.clone(),
            bark_action: self.bark_action.clone(),
            bark_url_template: self.bark_url_template.clone(),
        }
    }

    /// `resetSettings`, after the person confirmed: the defaults, except for the Push URL and the
    /// Device Key. The Device Key comes from the phone and the push URL may be a server of one's
    /// own, so a reset keeps both. Bark itself goes back to off. `kept` is the settings of the
    /// page, if it has any.
    pub fn after_reset(kept: Option<&Settings>) -> Settings {
        let defaults = Settings::default();
        match kept {
            Some(kept) => Settings {
                bark_url: kept.bark_url.clone(),
                bark_device_key: kept.bark_device_key.clone(),
                ..defaults
            },
            None => defaults,
        }
    }

    /// `testBarkNotification`, up to the call: either the line that says what is missing, or the
    /// line to show while sending and the body of the call. Only the Device Key has no default.
    pub fn bark_test(&self) -> Result<BarkTest, Notice> {
        if !self.bark_enabled {
            return Err(Notice::key("status.enableBarkFirst", Level::Warning));
        }
        if self.bark_device_key.is_empty() {
            return Err(Notice::key("status.configureBark", Level::Warning));
        }
        let mut body = Map::new();
        let mut put = |name: &str, value: String| {
            body.insert(name.to_owned(), Value::String(value));
        };
        put(
            SERVER.bark_url,
            url_or_default(&JsValue::String(self.bark_url.clone())),
        );
        put(SERVER.bark_device_key, self.bark_device_key.clone());
        put(SERVER.bark_icon, self.bark_icon.clone());
        put(SERVER.bark_action, self.bark_action.clone());
        put(
            SERVER.bark_url_template,
            url_template_or_default(&JsValue::String(self.bark_url_template.clone())),
        );
        body.extend(self.bark.for_test_json());
        Ok(BarkTest {
            sending: Notice::key("status.sendingBark", Level::Info),
            body,
        })
    }

    /// Store what a box changed.
    pub fn apply_edit(&mut self, edit: &Edit) {
        match edit {
            Edit::Flag(key, on) => match key {
                FlagKey::Enabled => self.enabled = *on,
                FlagKey::WebEnabled => self.web_enabled = *on,
                FlagKey::AutoRequestPermission => self.auto_request_permission = *on,
                FlagKey::SoundEnabled => self.sound_enabled = *on,
                FlagKey::SoundMute => self.sound_mute = *on,
                FlagKey::MobileVibrate => self.mobile_vibrate = *on,
                FlagKey::BarkEnabled => self.bark_enabled = *on,
            },
            Edit::SoundVolume(percent) => self.sound_volume = *percent,
            Edit::BarkUrl(text) => self.bark_url.clone_from(text),
            Edit::BarkDeviceKey(text) => self.bark_device_key.clone_from(text),
            Edit::BarkIcon(text) => self.bark_icon.clone_from(text),
            Edit::BarkAction(text) => self.bark_action.clone_from(text),
            Edit::BarkUrlTemplate(text) => self.bark_url_template.clone_from(text),
            Edit::Bark(field, value) => self.bark.set(*field, value.clone()),
        }
    }
}

/// What `notificationManager.updateConfig` takes.
#[derive(Debug, Clone, PartialEq)]
pub struct NotificationConfig {
    pub enabled: bool,
    pub web_enabled: bool,
    pub auto_request_permission: bool,
    pub sound_enabled: bool,
    pub sound_mute: bool,
    /// A fraction between 0 and 1: the percent of the settings divided by 100.
    pub sound_volume: f64,
    pub mobile_optimized: bool,
    pub mobile_vibrate: bool,
    pub bark_enabled: bool,
    pub bark_url: String,
    pub bark_device_key: String,
    pub bark_icon: String,
    pub bark_action: String,
    pub bark_url_template: String,
}

impl NotificationConfig {
    pub fn to_json(&self) -> Map<String, Value> {
        let mut map = Map::new();
        let mut put = |name: &str, value: Value| {
            map.insert(name.to_owned(), value);
        };
        put(PAGE.enabled, Value::Bool(self.enabled));
        put(PAGE.web_enabled, Value::Bool(self.web_enabled));
        put(
            PAGE.auto_request_permission,
            Value::Bool(self.auto_request_permission),
        );
        put(PAGE.sound_enabled, Value::Bool(self.sound_enabled));
        put(PAGE.sound_mute, Value::Bool(self.sound_mute));
        put(PAGE.sound_volume, js_number(self.sound_volume));
        put(PAGE.mobile_optimized, Value::Bool(self.mobile_optimized));
        put(PAGE.mobile_vibrate, Value::Bool(self.mobile_vibrate));
        put(PAGE.bark_enabled, Value::Bool(self.bark_enabled));
        put(PAGE.bark_url, Value::String(self.bark_url.clone()));
        put(
            PAGE.bark_device_key,
            Value::String(self.bark_device_key.clone()),
        );
        put(PAGE.bark_icon, Value::String(self.bark_icon.clone()));
        put(PAGE.bark_action, Value::String(self.bark_action.clone()));
        put(
            PAGE.bark_url_template,
            Value::String(self.bark_url_template.clone()),
        );
        map
    }
}

/// A test push that is ready to go.
#[derive(Debug, Clone, PartialEq)]
pub struct BarkTest {
    /// What the status line says while the call is on its way.
    pub sending: Notice,
    /// The body of the call to `/api/test-bark`.
    pub body: Map<String, Value>,
}

/// What Chrome says when the page reads `.status` of `null`. The old page showed the message of
/// whatever engine ran it, so the other engines word it differently.
pub const NULL_ANSWER_REASON: &str = "Cannot read properties of null (reading 'status')";

/// `testBarkNotification`, from the answer on. `body` is the JSON of the answer. `Err` of the
/// call, or an answer with no JSON, is [`bark_test_failed`] with the message of that error.
pub fn bark_test_outcome(response_ok: bool, body: &Value) -> Notice {
    let Value::Object(map) = body else {
        // `null` has no `status`, and the read throws. Any other value has none and says "failed".
        return if body.is_null() {
            bark_test_failed(NULL_ANSWER_REASON)
        } else {
            Notice::key("status.barkFailed", Level::Error)
        };
    };
    let message = map.get("message").map(JsValue::from);
    if response_ok && map.get("status") == Some(&Value::String("success".to_owned())) {
        // `showStatus(undefined)` shows nothing: the element takes `null` for `undefined`.
        let text = match message {
            None | Some(JsValue::Undefined | JsValue::Null) => String::new(),
            Some(other) => other.to_js_string(),
        };
        return Notice::text(text, Level::Success);
    }
    match message {
        Some(value) if value.is_truthy() => Notice::text(value.to_js_string(), Level::Error),
        _ => Notice::key("status.barkFailed", Level::Error),
    }
}

/// The line for a call that threw: `reason` is the message of the error.
pub fn bark_test_failed(reason: &str) -> Notice {
    let mut params = Params::new();
    params.insert("reason".to_owned(), JsValue::from(reason));
    Notice {
        say: Say::Key {
            key: "status.barkTestFailed",
            params,
        },
        level: Level::Error,
    }
}

/// What the server said to a save of the notification settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SyncOutcome {
    pub ok: bool,
    /// False when the server took the change but could not write it (the configuration file
    /// cannot be parsed): it holds until the server restarts.
    pub persisted: bool,
}

impl SyncOutcome {
    /// No answer, or an answer that said no.
    pub const FAILED: SyncOutcome = SyncOutcome {
        ok: false,
        persisted: false,
    };
}

/// `_postNotificationConfigToBackend`, from the answer on. `body` is `None` when the call threw
/// or the answer had no JSON.
pub fn sync_outcome(response_ok: bool, body: Option<&Value>) -> SyncOutcome {
    if response_ok
        && let Some(Value::Object(map)) = body
        && map.get("status") == Some(&Value::String("success".to_owned()))
    {
        // `persisted: false` is only ever sent as false.
        return SyncOutcome {
            ok: true,
            persisted: map.get("persisted") != Some(&Value::Bool(false)),
        };
    }
    SyncOutcome::FAILED
}

/// What the page says when the last save of a run is over.
pub fn sync_notice(outcome: SyncOutcome) -> Option<Notice> {
    if !outcome.ok {
        Some(Notice::key(
            "settings.notificationConfigSaveFailed",
            Level::Error,
        ))
    } else if !outcome.persisted {
        Some(Notice::key("settings.configNotPersisted", Level::Error))
    } else {
        None
    }
}

/// The seven check boxes that are one value each.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlagKey {
    Enabled,
    WebEnabled,
    AutoRequestPermission,
    SoundEnabled,
    SoundMute,
    MobileVibrate,
    BarkEnabled,
}

impl FlagKey {
    /// The box of the page: `settingMap` of the change handler.
    pub fn from_box(id: &str) -> Option<FlagKey> {
        Some(match id {
            "notification-enabled" => FlagKey::Enabled,
            "web-notification-enabled" => FlagKey::WebEnabled,
            "auto-request-permission" => FlagKey::AutoRequestPermission,
            "sound-notification-enabled" => FlagKey::SoundEnabled,
            "sound-mute" => FlagKey::SoundMute,
            "mobile-vibrate" => FlagKey::MobileVibrate,
            "bark-notification-enabled" => FlagKey::BarkEnabled,
            _ => return None,
        })
    }

    /// The name that the page keeps the value under.
    pub fn key(self) -> &'static str {
        match self {
            FlagKey::Enabled => PAGE.enabled,
            FlagKey::WebEnabled => PAGE.web_enabled,
            FlagKey::AutoRequestPermission => PAGE.auto_request_permission,
            FlagKey::SoundEnabled => PAGE.sound_enabled,
            FlagKey::SoundMute => PAGE.sound_mute,
            FlagKey::MobileVibrate => PAGE.mobile_vibrate,
            FlagKey::BarkEnabled => PAGE.bark_enabled,
        }
    }
}

/// One value of the settings that a box changes.
#[derive(Debug, Clone, PartialEq)]
pub enum Edit {
    Flag(FlagKey, bool),
    /// In percent, as `parseInt` reads the box: NaN when the box holds no number.
    SoundVolume(f64),
    BarkUrl(String),
    BarkDeviceKey(String),
    BarkIcon(String),
    BarkAction(String),
    BarkUrlTemplate(String),
    /// A Bark option, read by its reader.
    Bark(Field, BarkValue),
}

/// What the `change` handler of the page does with a box.
#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    /// Not a box of the settings.
    Ignored,
    /// A Bark option that the server would refuse. The box goes back to what was kept, and the two
    /// boxes with a strict format also say what the format is.
    Refused { warning: Option<Notice> },
    /// Store `edit`, then save, apply and send. `rewrite` is the text to write into the box: the
    /// box shows what the server keeps (a number cut to its range, a line with its spaces folded),
    /// not what was typed.
    Store { edit: Edit, rewrite: Option<String> },
}

/// The `change` handler of the page, for the box `id`. `checked` is the state of a check box and
/// `value` the text of any other box.
pub fn change_for_input(id: &str, checked: bool, value: &str) -> Change {
    let store = |edit| Change::Store {
        edit,
        rewrite: None,
    };
    if let Some(key) = FlagKey::from_box(id) {
        return store(Edit::Flag(key, checked));
    }
    let text = || value.to_owned();
    match id {
        "sound-volume" => return store(Edit::SoundVolume(jscompat::parse_int(value))),
        "bark-url" => return store(Edit::BarkUrl(text())),
        "bark-device-key" => return store(Edit::BarkDeviceKey(text())),
        "bark-icon" => return store(Edit::BarkIcon(text())),
        "bark-action" => return store(Edit::BarkAction(text())),
        "bark-url-template" => return store(Edit::BarkUrlTemplate(text())),
        _ => {}
    }
    let Some(option) = option_by_id(id) else {
        return Change::Ignored;
    };
    let input = if option.flag {
        JsValue::Bool(checked)
    } else {
        JsValue::String(value.to_owned())
    };
    match option.read(&input) {
        None => Change::Refused {
            warning: option.invalid.map(|key| Notice::key(key, Level::Warning)),
        },
        Some(read) => {
            let shown = read.display();
            Change::Store {
                rewrite: (!option.flag && value != shown).then_some(shown),
                edit: Edit::Bark(option.field, read),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn an_answer_that_the_old_script_cannot_read_is_named_by_the_property_it_fails_on() {
        assert_eq!(
            Settings::server_read_error(&Value::Null),
            Some("Cannot read properties of null (reading 'status')")
        );
        assert_eq!(
            Settings::server_read_error(&json!({"status": "success"})),
            Some("Cannot read properties of undefined (reading 'enabled')")
        );
        assert_eq!(
            Settings::server_read_error(&json!({"status": "success", "config": null})),
            Some("Cannot read properties of null (reading 'enabled')")
        );
    }

    #[test]
    fn an_answer_that_reads_without_a_throw_has_no_error() {
        for answer in [
            json!({}),
            json!({"status": "error"}),
            json!({"status": "error", "config": null}),
            json!({"status": "success", "config": {}}),
            json!({"status": "success", "config": "x"}),
            json!([]),
            json!("x"),
            json!(5),
        ] {
            assert_eq!(Settings::server_read_error(&answer), None, "{answer}");
        }
    }

    #[test]
    fn an_answer_gives_settings_only_as_a_success_with_a_config() {
        let gives = |answer: Value| Settings::from_answer(&answer).is_some();
        assert!(gives(json!({"status": "success", "config": {}})));
        assert!(gives(json!({"status": "success", "config": "x"})));
        assert!(!gives(json!({"status": "success"})));
        assert!(!gives(json!({"status": "success", "config": null})));
        assert!(!gives(json!({"status": "error", "config": {}})));
        assert!(!gives(Value::Null));
        assert!(!gives(json!([])));
    }
}
