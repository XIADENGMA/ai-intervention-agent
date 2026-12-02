//! Log levels the way Python numbers and names them, and the rules that pick one.

use std::borrow::Cow;
use std::fmt;

use serde::Serialize;

use crate::pycompat;

/// The level of a logger or handler that has none of its own.
pub const NOTSET: i64 = 0;
pub const DEBUG: i64 = 10;
pub const INFO: i64 = 20;
pub const WARNING: i64 = 30;
pub const ERROR: i64 = 40;
pub const CRITICAL: i64 = 50;

/// The five names the environment variable, the config file and the log-level route accept.
pub const VALID_LOG_LEVELS: [&str; 5] = ["DEBUG", "INFO", "WARNING", "ERROR", "CRITICAL"];

/// The name of the environment variable that overrides the config file.
pub const LOG_LEVEL_ENV_VAR: &str = "AI_INTERVENTION_AGENT_LOG_LEVEL";

/// Python prints the tuple of valid names inside its messages. This is that text.
const VALID_LEVELS_REPR: &str = "('DEBUG', 'INFO', 'WARNING', 'ERROR', 'CRITICAL')";

/// A level that a user can pick.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LogLevel {
    Debug,
    Info,
    Warning,
    Error,
    Critical,
}

impl LogLevel {
    pub const ALL: [LogLevel; 5] = [
        LogLevel::Debug,
        LogLevel::Info,
        LogLevel::Warning,
        LogLevel::Error,
        LogLevel::Critical,
    ];

    pub fn number(self) -> i64 {
        match self {
            LogLevel::Debug => DEBUG,
            LogLevel::Info => INFO,
            LogLevel::Warning => WARNING,
            LogLevel::Error => ERROR,
            LogLevel::Critical => CRITICAL,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            LogLevel::Debug => "DEBUG",
            LogLevel::Info => "INFO",
            LogLevel::Warning => "WARNING",
            LogLevel::Error => "ERROR",
            LogLevel::Critical => "CRITICAL",
        }
    }

    /// The level for an upper-case name.
    pub fn from_name(name: &str) -> Option<LogLevel> {
        LogLevel::ALL.into_iter().find(|level| level.name() == name)
    }

    /// The level for a name in any case with white space around it, as `str.strip().upper()`
    /// followed by a lookup does in Python.
    pub fn parse(text: &str) -> Option<LogLevel> {
        LogLevel::from_name(&pycompat::strip(text).to_uppercase())
    }
}

impl fmt::Display for LogLevel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// `logging.getLevelName` for a number: the standard names, and `Level N` for the rest.
pub fn level_name(level_no: i64) -> Cow<'static, str> {
    match level_no {
        NOTSET => Cow::Borrowed("NOTSET"),
        DEBUG => Cow::Borrowed("DEBUG"),
        INFO => Cow::Borrowed("INFO"),
        WARNING => Cow::Borrowed("WARNING"),
        ERROR => Cow::Borrowed("ERROR"),
        CRITICAL => Cow::Borrowed("CRITICAL"),
        other => Cow::Owned(format!("Level {other}")),
    }
}

/// Phrases that move a message to a fixed level, whatever level the caller asked for. The first
/// phrase found in the message wins.
const LEVEL_MAPPING: [(&str, i64); 9] = [
    ("收到反馈请求", DEBUG),
    ("Web UI 配置加载成功", DEBUG),
    ("启动反馈界面", DEBUG),
    ("Web 服务已在运行", DEBUG),
    ("内容已更新", INFO),
    ("等待用户反馈", INFO),
    ("收到用户反馈", INFO),
    ("服务启动失败", ERROR),
    ("配置加载失败", ERROR),
];

/// The level a message is logged at: the level of the first known phrase it contains, or the
/// level the caller asked for.
pub fn effective_level(message: &str, requested: i64) -> i64 {
    LEVEL_MAPPING
        .iter()
        .find(|(phrase, _)| message.contains(phrase))
        .map_or(requested, |(_, level)| *level)
}

/// The log-level state that `GET /api/system/log-level` returns.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LevelSnapshot {
    pub root_level: String,
    pub aiia_level: String,
    pub valid_levels: Vec<String>,
}

/// What `POST /api/system/log-level` returns after it changed the level.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LevelChange {
    pub old_level: String,
    pub new_level: String,
    pub logger: String,
}

/// A level name that is not one of [`VALID_LOG_LEVELS`]. The message is Python's text.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("log level '{given}' is not valid; valid={}", VALID_LEVELS_REPR)]
pub struct LevelError {
    pub given: String,
}

/// A line that picking the level wants logged, for the caller to write at `level`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LevelNotice {
    pub level: i64,
    pub text: String,
}

/// What the environment variable and the config file say about the level.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedLevel {
    pub level: LogLevel,
    pub notices: Vec<LevelNotice>,
}

/// `get_log_level_from_config`: the environment variable wins when it names a level. A set but
/// invalid variable is reported and the config value is tried. An invalid config value gives
/// WARNING.
///
/// `env` is the raw value of [`LOG_LEVEL_ENV_VAR`] and `config` the `web_ui.log_level` text.
pub fn resolve_log_level(env: Option<&str>, config: &str) -> ResolvedLevel {
    let mut notices = Vec::new();
    if let Some(raw) = env
        && !pycompat::strip(raw).is_empty()
    {
        if let Some(level) = LogLevel::parse(raw) {
            return ResolvedLevel { level, notices };
        }
        notices.push(LevelNotice {
            level: WARNING,
            text: format!(
                "环境变量 {LOG_LEVEL_ENV_VAR}='{raw}' 不是有效日志级别，\
                 有效值: {VALID_LEVELS_REPR}；尝试退回 config / 默认值。"
            ),
        });
    }

    if let Some(level) = LogLevel::from_name(&config.to_uppercase()) {
        return ResolvedLevel { level, notices };
    }
    notices.push(LevelNotice {
        level: WARNING,
        text: format!("无效的日志级别 '{config}'，有效值: {VALID_LEVELS_REPR}，使用默认值 WARNING"),
    });
    ResolvedLevel {
        level: LogLevel::Warning,
        notices,
    }
}
