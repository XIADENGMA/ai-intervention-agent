//! The skill catalog behind the `/` picker of the reply box. Port of `skill_catalog.py`.
//!
//! Typing `/` in the reply box lists the agent skills and the custom commands that are installed
//! on the machine that runs the Web UI. A skill is a folder that holds a `SKILL.md` whose front
//! matter has a `name` and a `description`. A command is a Markdown file that sits directly in a
//! directory called `commands` or `prompts`. `[feedback] skill_dirs` says which directories to
//! scan. The token `auto` stands for the well-known places under the working directory and the
//! home directory.
//!
//! Only display data leaves this module: name, token, description, kind and a short label of the
//! directory. No file body and no absolute path is returned. A scan is bounded by a depth, a
//! number of entries per directory, a number of bytes per file and a time budget, so that a huge
//! or hostile directory cannot stall the Web UI.
//!
//! The parts, from the bottom: [`frontmatter`] reads the YAML subset, [`entry`] turns a file into
//! a picker row and chooses the token, [`roots`] turns the setting into directories, [`scan`] walks
//! them, and [`cache`] keeps the answer for 30 seconds. The walk reads the clock in the same
//! places as the Python code, so a test that drives a fake clock sees the same cut-off.

mod cache;
mod entry;
mod frontmatter;
mod roots;
mod scan;

use serde_json::{Value, json};

pub use crate::config::dirs::{DEFAULT_SKILL_DIRS, normalize_skill_dirs};
pub use cache::SkillCache;
pub use entry::{
    build_entry, clip, ignorecase_is, is_control, is_slash_safe, is_trigger_continue,
    is_trigger_start, slash_token,
};
pub use frontmatter::parse_frontmatter;
pub use roots::{SkillRoot, resolve_skill_roots};
pub use scan::{decode_head, scan_roots};

pub const SKILL_FILE_NAME: &str = "SKILL.md";
/// A directory with one of these names (in any case) holds commands, not skills.
pub const COMMAND_DIR_NAMES: [&str; 2] = ["commands", "prompts"];

/// Rows in one catalog.
pub const MAX_ENTRIES: usize = 1000;
/// Levels of subdirectories below a root. The root is level 0.
pub const MAX_SCAN_DEPTH: usize = 4;
/// Names read from one directory.
pub const MAX_DIR_ENTRIES: usize = 4000;
/// Bytes read from the head of one file.
pub const MAX_FRONTMATTER_BYTES: usize = 16 * 1024;
/// Characters of a name, and of a token that is made from a name.
pub const MAX_NAME_LENGTH: usize = 64;
pub const MAX_DESCRIPTION_LENGTH: usize = 300;
/// Seconds one scan may run.
pub const SCAN_BUDGET_SECONDS: f64 = 3.0;
/// Seconds a catalog is kept.
pub const CACHE_TTL_SECONDS: f64 = 30.0;

/// What a row is. The order is the order of the words, which the final sort relies on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    Command,
    Skill,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Command => "command",
            Self::Skill => "skill",
        }
    }
}

/// One row of the `/` picker (`SkillEntry`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillEntry {
    pub name: String,
    /// The word that goes after the `/`.
    pub insert: String,
    pub description: String,
    pub kind: Kind,
    /// The short label of the directory, such as `~/.cursor/skills`.
    pub source: String,
}

impl SkillEntry {
    pub fn to_json(&self) -> Value {
        json!({
            "name": self.name,
            "insert": self.insert,
            "description": self.description,
            "kind": self.kind.as_str(),
            "source": self.source,
        })
    }
}

/// The answer of a scan (`Catalog`). `truncated` says that a limit cut it short: the number of
/// rows or the time.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Catalog {
    pub skills: Vec<SkillEntry>,
    pub truncated: bool,
}

impl Catalog {
    pub fn to_json(&self) -> Value {
        json!({
            "skills": self.skills.iter().map(SkillEntry::to_json).collect::<Vec<_>>(),
            "truncated": self.truncated,
        })
    }
}
