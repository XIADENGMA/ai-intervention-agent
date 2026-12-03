//! The `rm -rf` advice of the legacy-config warning is safe to paste into a shell.
//!
//! Locks `tests/test_legacy_config_advice_is_quoted_r1051.py`. On macOS an older version may have
//! left `~/.config/ai-intervention-agent` beside the standard directory, with another content.
//! The warning then suggests deleting the leftover with `rm -rf` between backticks. The path in
//! that command goes through the quoting of a POSIX shell, so a home with a blank, an apostrophe
//! or a `$` removes the one directory that the warning names and nothing else. These tests run the
//! real `find_config_file` over throwaway homes with such names.

mod config_log_support;

use std::fs;
use std::path::PathBuf;

use ai_intervention_agent::config::env::MapEnv;
use ai_intervention_agent::config::paths::{PathContext, Platform, find_config_file};
use config_log_support::capture;
use tracing::Level;

const NOW: f64 = 1_800_000_000.0;

/// The words of a command line as a POSIX shell reads them, for the quoting that `shlex.quote`
/// writes: blanks split words, single quotes keep every character, double quotes keep every
/// character but a backslash before `"`, `\`, `$` or a backtick, and a backslash outside quotes
/// escapes the next character. Python's test uses `shlex.split` for this.
fn split_words(text: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut started = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            c if c.is_whitespace() => {
                if started {
                    words.push(std::mem::take(&mut word));
                    started = false;
                }
            }
            '\'' => {
                started = true;
                for quoted in chars.by_ref() {
                    if quoted == '\'' {
                        break;
                    }
                    word.push(quoted);
                }
            }
            '"' => {
                started = true;
                while let Some(quoted) = chars.next() {
                    match quoted {
                        '"' => break,
                        '\\' => match chars.peek() {
                            Some(&next) if matches!(next, '"' | '\\' | '$' | '`') => {
                                word.push(next);
                                chars.next();
                            }
                            _ => word.push('\\'),
                        },
                        other => word.push(other),
                    }
                }
            }
            '\\' => {
                started = true;
                if let Some(next) = chars.next() {
                    word.push(next);
                }
            }
            other => {
                started = true;
                word.push(other);
            }
        }
    }
    if started {
        words.push(word);
    }
    words
}

/// The one `rm` command of the warning, and the leftover directory it must remove. The home has
/// the name `home_name`, a standard config and a leftover with another content.
fn advice(home_name: &str) -> (String, PathBuf) {
    let tmp = tempfile::Builder::new()
        .prefix("aiia-advice-")
        .tempdir()
        .expect("temp dir");
    let home = tmp.path().join(home_name);
    let standard = home
        .join("Library")
        .join("Application Support")
        .join("ai-intervention-agent");
    let legacy = home.join(".config").join("ai-intervention-agent");
    fs::create_dir_all(&standard).expect("standard dir");
    fs::create_dir_all(&legacy).expect("legacy dir");
    fs::write(standard.join("config.toml"), "standard = \"yes\"\n").expect("standard file");
    fs::write(legacy.join("config.toml"), "legacy = \"yes\"\n").expect("legacy file");

    let home_text = home.to_string_lossy().into_owned();
    let env = MapEnv::new([
        ("AI_INTERVENTION_AGENT_USER_MODE", "1"),
        ("HOME", &home_text),
    ]);
    let ctx = PathContext {
        platform: Platform::MacOs,
        env: &env,
        cwd: None,
        exe: None,
    };
    let (_found, lines) = capture(|| find_config_file(&ctx, "config.toml", NOW));

    let output = lines
        .iter()
        .filter(|line| line.level <= Level::WARN)
        .map(|line| line.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    // The text between a pair of backticks, as `` `([^`]+)` `` finds it.
    let found: Vec<&str> = output
        .split('`')
        .skip(1)
        .step_by(2)
        .filter(|text| !text.is_empty())
        .collect();
    let commands: Vec<&str> = found
        .iter()
        .copied()
        .filter(|text| text.starts_with("rm "))
        .collect();
    assert_eq!(
        commands.len(),
        1,
        "one rm command in the warning: {found:?}"
    );
    (commands[0].to_owned(), legacy)
}

fn the_command_removes_the_one_leftover_directory(home_name: &str) {
    let (command, legacy) = advice(home_name);

    assert_eq!(
        split_words(&command),
        [
            "rm".to_owned(),
            "-rf".to_owned(),
            legacy.to_string_lossy().into_owned()
        ],
        "{command}"
    );
}

#[test]
fn a_home_with_a_space() {
    the_command_removes_the_one_leftover_directory("Jo Doe");
}

#[test]
fn a_home_with_a_space_and_an_apostrophe() {
    the_command_removes_the_one_leftover_directory("Jo Doe's home");
}

#[test]
fn a_home_with_shell_characters() {
    the_command_removes_the_one_leftover_directory(r#"a $HOME; "b" & c"#);
}

#[test]
fn a_path_that_needs_no_quotes_gets_none() {
    let (command, legacy) = advice("jdoe");

    assert_eq!(command, format!("rm -rf {}", legacy.display()));
}
