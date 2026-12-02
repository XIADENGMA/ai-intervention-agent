//! The four rows of the environment block of the dialog: what this browser can do about
//! notifications.
//!
//! Replaces `getStatusIcon` and `updateStatus` of `settings-manager.js` (`:801-900`). The page
//! reads what the browser says, this module words it, and the page writes the four strings with
//! `innerHTML`. Nothing here reads the browser, and the words come from a lookup that the caller
//! passes in.
//!
//! The rows are HTML because each starts with an inline icon. The text after the icon is a message
//! of the page and is not escaped, as on the old page: it comes from the locale tables, and the
//! origin comes from `window.location`, which holds no markup.

const SUCCESS: &str = r##"<svg class="status-icon status-icon-success" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" style="width: 16px; height: 16px; vertical-align: middle; margin-right: 4px; color: #4CAF50;"><polyline points="20 6 9 17 4 12"></polyline></svg>"##;
const ERROR: &str = r##"<svg class="status-icon status-icon-error" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" style="width: 16px; height: 16px; vertical-align: middle; margin-right: 4px; color: #F44336;"><line x1="18" y1="6" x2="6" y2="18"></line><line x1="6" y1="6" x2="18" y2="18"></line></svg>"##;
const WARNING: &str = r##"<svg class="status-icon status-icon-warning" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" style="width: 16px; height: 16px; vertical-align: middle; margin-right: 4px; color: #FF9800;"><path d="M10.29 3.86L1.82 18a2 2 0 0 0 1.71 3h16.94a2 2 0 0 0 1.71-3L13.71 3.86a2 2 0 0 0-3.42 0z"></path><line x1="12" y1="9" x2="12" y2="13"></line><line x1="12" y1="17" x2="12.01" y2="17"></line></svg>"##;
const PAUSED: &str = r##"<svg class="status-icon status-icon-paused" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" style="width: 16px; height: 16px; vertical-align: middle; margin-right: 4px; color: #9E9E9E;"><rect x="6" y="4" width="4" height="16"></rect><rect x="14" y="4" width="4" height="16"></rect></svg>"##;

/// The icon in front of a row. `getStatusIcon(type)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Success,
    Error,
    Warning,
    Paused,
}

impl Icon {
    /// The icon for the word that `getStatusIcon` takes. A word that names no icon is the warning.
    pub fn parse(word: &str) -> Icon {
        match word {
            "success" => Icon::Success,
            "error" => Icon::Error,
            "paused" => Icon::Paused,
            _ => Icon::Warning,
        }
    }

    /// The inline SVG, with the fixed style of the old page.
    pub fn html(self) -> &'static str {
        match self {
            Icon::Success => SUCCESS,
            Icon::Error => ERROR,
            Icon::Warning => WARNING,
            Icon::Paused => PAUSED,
        }
    }
}

/// `Notification.permission` as the rows tell it apart: granted, denied, and everything else, which
/// reads as "not asked yet".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Permission {
    Granted,
    Denied,
    Other,
}

impl Permission {
    pub fn parse(word: &str) -> Permission {
        match word {
            "granted" => Permission::Granted,
            "denied" => Permission::Denied,
            _ => Permission::Other,
        }
    }
}

/// What `updateStatus` reads off the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Env<'a> {
    /// `notificationManager.isSupported`.
    pub supported: bool,
    /// `notificationManager.permission`.
    pub permission: Permission,
    /// `notificationManager.audioContext.state`, or `None` when the manager has no audio context.
    pub audio: Option<&'a str>,
    /// `window.isSecureContext`, or `None` when the browser does not say.
    pub secure: Option<bool>,
    /// `window.location.origin`, or the empty text when there is none.
    pub origin: &'a str,
}

/// The four rows, as HTML.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rows {
    pub browser: String,
    pub permission: String,
    pub audio: String,
    pub secure: String,
}

/// The message of the page for a key, with the arguments as name and value pairs.
pub type Words<'a> = dyn Fn(&str, &[(&str, &str)]) -> String + 'a;

/// The rows of `updateStatus`. `say(key, args)` is the message of the page for `key`.
pub fn rows(env: &Env<'_>, say: &Words<'_>) -> Rows {
    let row = |icon: Icon, text: String| format!("{}{}", icon.html(), text);
    let plain = |key: &str| say(key, &[]);

    let browser = if !env.supported {
        row(Icon::Error, plain("env.notSupported"))
    } else if env.secure == Some(false) {
        row(Icon::Warning, plain("env.supportedLimited"))
    } else {
        row(Icon::Success, plain("env.supported"))
    };

    let secure = match env.secure {
        Some(true) => row(
            Icon::Success,
            if env.origin.is_empty() {
                plain("env.secure")
            } else {
                say("env.secureOrigin", &[("origin", env.origin)])
            },
        ),
        Some(false) => row(
            Icon::Warning,
            if env.origin.is_empty() {
                plain("env.insecure")
            } else {
                say("env.insecureOrigin", &[("origin", env.origin)])
            },
        ),
        None => row(Icon::Warning, plain("env.unknown")),
    };

    let permission = if env.secure == Some(false) {
        row(Icon::Warning, plain("env.permLimited"))
    } else {
        match env.permission {
            Permission::Granted => row(Icon::Success, plain("env.permGranted")),
            Permission::Denied => row(Icon::Error, plain("env.permDenied")),
            Permission::Other => row(Icon::Warning, plain("env.permNotRequested")),
        }
    };

    let audio = match env.audio {
        None => row(Icon::Error, plain("env.audioUnavailable")),
        Some("running") => row(Icon::Success, plain("env.audioRunning")),
        Some("suspended") => row(Icon::Paused, plain("env.audioPaused")),
        Some("closed") => row(Icon::Error, plain("env.audioClosed")),
        // Any other state is shown as the browser spells it.
        Some(state) => row(Icon::Warning, state.to_owned()),
    };

    Rows {
        browser,
        permission,
        audio,
        secure,
    }
}
