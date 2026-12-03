//! The file name that the editor panel sends with an image.
//!
//! The panel (`packages/vscode/webview-ui.js`) stays JavaScript, so no Rust code has this
//! function. `TestTheWebview.test_it_sends_the_dots_of_a_name_as_they_are` in
//! `tests/test_filename_with_dots_is_not_a_path_r880.py` runs `sanitizeFileName` under node and
//! expects a name with two dots in it to come out as it went in. This test runs the same function
//! the same way and makes the same assertion, so that the check outlives the Python test.
//!
//! The panel must not turn `..` into something else, because the server takes it as a plain part
//! of a name since r880. A change of the function that did so would send names that the server
//! then rejects or stores under another name.
//!
//! It is skipped when node is not installed, as the Python test is.

use std::io::ErrorKind;
use std::path::PathBuf;
use std::process::Command;

fn panel() -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("packages/vscode/webview-ui.js");
    std::fs::read_to_string(&path).expect("the script of the editor panel")
}

/// The text of the function that `marker` opens, up to the brace that closes it.
fn extract_function(source: &str, marker: &str) -> String {
    let start = source
        .find(marker)
        .unwrap_or_else(|| panic!("no {marker:?} in the panel script"));
    let open = start
        + source[start..]
            .find('{')
            .unwrap_or_else(|| panic!("{marker:?} has no body"));
    let mut depth = 0_i32;
    for (offset, c) in source[open..].char_indices() {
        match c {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return source[start..=open + offset].to_string();
                }
            }
            _ => {}
        }
    }
    panic!("{marker:?} is not closed");
}

/// Locks `test_it_sends_the_dots_of_a_name_as_they_are`.
#[test]
fn the_panel_sends_the_dots_of_a_name_as_they_are() {
    let function = extract_function(&panel(), "function sanitizeFileName(");
    let script = format!(
        "{function}\nprocess.stdout.write(JSON.stringify(\
         ['a..b.png', 'report..final.png', 'x..'].map(sanitizeFileName)));"
    );
    let output = match Command::new("node").arg("-e").arg(&script).output() {
        Ok(output) => output,
        Err(error) if error.kind() == ErrorKind::NotFound => {
            eprintln!("skipped: node is not installed");
            return;
        }
        Err(error) => panic!("node did not start: {error}"),
    };
    assert!(
        output.status.success(),
        "node: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let names: Vec<String> = serde_json::from_slice(&output.stdout).expect("a JSON list of names");
    assert_eq!(names, ["a..b.png", "report..final.png", "x.."]);
}
