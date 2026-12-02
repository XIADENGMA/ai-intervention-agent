//! Task ids: a readable project prefix and a random UUID.
//!
//! The id goes into URL paths, query strings, CSS attribute selectors, HTML attributes and log
//! lines. The prefix keeps letters and digits of any script, the combining marks that follow
//! them and `._-`. Everything else becomes `-`.

use super::charclass_table::{ALNUM, MARKS};

fn in_ranges(table: &[(u32, u32)], c: char) -> bool {
    let code = c as u32;
    table
        .binary_search_by(|&(first, last)| {
            if code < first {
                std::cmp::Ordering::Greater
            } else if code > last {
                std::cmp::Ordering::Less
            } else {
                std::cmp::Ordering::Equal
            }
        })
        .is_ok()
}

/// `str.isalnum()`.
fn is_alnum(c: char) -> bool {
    in_ranges(ALNUM, c)
}

/// Whether the general category of `c` starts with `M`.
fn is_mark(c: char) -> bool {
    in_ranges(MARKS, c)
}

/// The readable prefix for the working directory name `name`. It falls back to `task` when the
/// name has no readable character.
pub fn prefix_for(name: &str) -> String {
    let mut kept: Vec<char> = Vec::with_capacity(name.len());
    for c in name.chars() {
        let readable = is_alnum(c) || matches!(c, '.' | '_' | '-');
        let attached_mark = kept.last().is_some_and(|&last| last != '-') && is_mark(c);
        kept.push(if readable || attached_mark { c } else { '-' });
    }
    let mut squeezed = String::with_capacity(kept.len());
    let mut previous_dash = false;
    for c in kept {
        if c == '-' {
            if previous_dash {
                continue;
            }
            previous_dash = true;
        } else {
            previous_dash = false;
        }
        squeezed.push(c);
    }
    let trimmed = squeezed.trim_matches('-');
    if trimmed.is_empty() {
        "task".to_owned()
    } else {
        trimmed.to_owned()
    }
}

fn random_bytes() -> [u8; 16] {
    let mut bytes = [0_u8; 16];
    if getrandom::fill(&mut bytes).is_err() {
        use std::hash::{BuildHasher, Hasher};
        for chunk in bytes.chunks_mut(8) {
            let word = std::collections::hash_map::RandomState::new()
                .build_hasher()
                .finish()
                .to_le_bytes();
            chunk.copy_from_slice(&word[..chunk.len()]);
        }
    }
    bytes
}

/// A random UUID of version 4 in the lower-case form with hyphens, as `str(uuid.uuid4())`.
pub fn uuid4() -> String {
    let mut bytes = random_bytes();
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let mut text = String::with_capacity(36);
    for (index, byte) in bytes.iter().enumerate() {
        if matches!(index, 4 | 6 | 8 | 10) {
            text.push('-');
        }
        text.push_str(&format!("{byte:02x}"));
    }
    text
}

/// A new task id: `<prefix>-<uuid4>`. `cwd_name` is the last part of the working directory, or
/// `None` when the directory is gone.
pub fn generate(cwd_name: Option<&str>) -> String {
    format!("{}-{}", prefix_for(cwd_name.unwrap_or("")), uuid4())
}

/// The last component of the working directory, as `Path.cwd().name`.
pub fn current_dir_name() -> Option<String> {
    let cwd = std::env::current_dir().ok()?;
    Some(
        cwd.file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uuid_has_the_version_and_variant_bits() {
        let id = uuid4();
        assert_eq!(id.len(), 36);
        assert_eq!(id.as_bytes()[14], b'4');
        assert!(matches!(id.as_bytes()[19], b'8' | b'9' | b'a' | b'b'));
        assert_eq!(id.matches('-').count(), 4);
    }

    #[test]
    fn prefix_falls_back_to_task() {
        assert_eq!(prefix_for(""), "task");
        assert_eq!(prefix_for("###"), "task");
        assert_eq!(prefix_for("my project"), "my-project");
    }
}
