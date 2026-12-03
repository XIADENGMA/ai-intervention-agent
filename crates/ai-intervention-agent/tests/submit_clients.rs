//! The page clients send a picture in a field whose name starts with `image_`.
//!
//! The server reads no other field as a picture, so a client that sends one under another name
//! sends a refused request. The Python test read the page scripts `app.js` and `multi_task.js` and
//! the extension script. The page is Rust now, so this asks the form of the Rust page for its
//! field names, and reads the source of the extension as before.

use std::path::PathBuf;

use aiia_ui_core::submit::{FieldValue, answer_fields};
use regex::Regex;

// tests/test_files_need_an_image_field_to_count_r1071.py::TestOneDefinitionOfWhatAnImageFieldIs::test_every_client_sends_pictures_in_image_fields
#[test]
fn the_rust_page_sends_pictures_in_image_fields() {
    let fields = answer_fields("text", &[], false, &[true, false, true, true]);
    let images: Vec<&str> = fields
        .iter()
        .filter(|field| matches!(field.value, FieldValue::Image(_)))
        .map(|field| field.name.as_str())
        .collect();
    assert_eq!(images, ["image_0", "image_2", "image_3"]);
    for field in &fields {
        if !matches!(field.value, FieldValue::Image(_)) {
            assert!(
                !field.name.starts_with("image"),
                "{} is not a picture but looks like one",
                field.name
            );
        }
    }
}

#[test]
fn the_extension_sends_pictures_in_image_fields() {
    let appended = Regex::new(r#"append\(\s*[`'"]image_"#).expect("a valid pattern");
    let elsewhere =
        Regex::new(r#"append\(\s*[`'"](?:images|image|photo|file)[`'"]"#).expect("a valid pattern");
    let client = "packages/vscode/webview-ui.js";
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
