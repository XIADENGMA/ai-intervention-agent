//! The page clients send a picture in a field whose name starts with `image_`.
//!
//! The server reads no other field as a picture, so a client that sends one under another name
//! sends a refused request. The Rust server still serves the page scripts of the Python package
//! and the extension still ships its own, so this reads the same three files as the Python test.
//! A Rust page client replaces them at the cutover, and its own test replaces this one.

use std::path::PathBuf;

use regex::Regex;

const CLIENTS: [&str; 3] = [
    "src/ai_intervention_agent/static/js/app.js",
    "src/ai_intervention_agent/static/js/multi_task.js",
    "packages/vscode/webview-ui.js",
];

// tests/test_files_need_an_image_field_to_count_r1071.py::TestOneDefinitionOfWhatAnImageFieldIs::test_every_client_sends_pictures_in_image_fields
#[test]
fn every_client_sends_pictures_in_image_fields() {
    let appended = Regex::new(r#"append\(\s*[`'"]image_"#).expect("a valid pattern");
    let elsewhere =
        Regex::new(r#"append\(\s*[`'"](?:images|image|photo|file)[`'"]"#).expect("a valid pattern");
    for client in CLIENTS {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join(client);
        let text = std::fs::read_to_string(&path).expect("the source of the client");
        assert!(appended.is_match(&text), "{client} appends no image_ field");
        assert!(
            !elsewhere.is_match(&text),
            "{client} puts a picture in another field"
        );
    }
}
